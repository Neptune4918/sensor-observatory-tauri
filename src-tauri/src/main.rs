#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serialport::SerialPort;
use tauri::Emitter;

type SharedPort = Arc<Mutex<Option<Box<dyn SerialPort>>>>;

#[tauri::command]
fn serial_list() -> Result<Vec<String>, String> {
    let ports = serialport::available_ports()
        .map_err(|error| error.to_string())?;

    Ok(ports
        .into_iter()
        .map(|port| port.port_name)
        .collect())
}

#[tauri::command]
fn serial_open(
    port_name: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedPort>,
) -> Result<(), String> {
    {
        let mut guard = state
            .lock()
            .map_err(|error| error.to_string())?;
        *guard = None;
    }

    let mut port = serialport::new(&port_name, 115200)
        .timeout(Duration::from_millis(250))
        .data_bits(serialport::DataBits::Eight)
        .stop_bits(serialport::StopBits::One)
        .parity(serialport::Parity::None)
        .open()
        .map_err(|error| {
            let text = error.to_string();
            let normalized = text.to_lowercase();
            if normalized.contains("access is denied")
                || normalized.contains("access denied")
                || normalized.contains("permission")
            {
                format!(
                    "ACCESS_DENIED: COM портът {port_name} е зает от друга програма или е недостъпен. \
Затворете другия serial terminal/monitor, издърпайте USB устройството за 2 секунди и опитайте отново."
                )
            } else if normalized.contains("not found") || normalized.contains("doesn't exist") {
                format!(
                    "PORT_NOT_FOUND: COM портът {port_name} вече не съществува. Натиснете ↻ и избирайте порта отново."
                )
            } else {
                format!("SERIAL_OPEN_FAILED: {text}")
            }
        })?;

    port.write_all(b"CLR\r\n")
        .map_err(|error| format!("SERIAL_RESET_FAILED: {error}"))?;
    port.flush()
        .map_err(|error| format!("SERIAL_RESET_FAILED: {error}"))?;

    {
        let mut guard = state
            .lock()
            .map_err(|error| error.to_string())?;
        *guard = Some(port);
    }

    let reader_app = app;
    let reader_state = state.inner().clone();
    thread::spawn(move || {
        let mut buffer = [0u8; 1024];
        let mut line_buffer = String::new();
        loop {
            let read_result = {
                let mut guard = match reader_state.lock() {
                    Ok(guard) => guard,
                    Err(_) => break,
                };
                match guard.as_mut() {
                    Some(reader) => reader.read(&mut buffer),
                    None => break,
                }
            };

            match read_result {
                Ok(0) => thread::sleep(Duration::from_millis(20)),
                Ok(count) => {
                    let raw = String::from_utf8_lossy(&buffer[..count]).into_owned();
                    let _ = reader_app.emit("serial:raw", raw.clone());
                    line_buffer.push_str(&raw);
                    loop {
                        let line_end = line_buffer
                            .find('\n')
                            .or_else(|| line_buffer.find('\r'));
                        let Some(index) = line_end else {
                            break;
                        };
                        let line = line_buffer[..index].trim().to_string();
                        line_buffer = line_buffer[index + 1..].to_string();
                        if !line.is_empty() {
                            let _ = reader_app.emit("serial:data", line);
                        }
                    }
                }
                Err(ref error) if error.kind() == std::io::ErrorKind::TimedOut => {}
                Err(error) => {
                    let _ = reader_app.emit("serial:status", format!("USB error: {error}"));
                    break;
                }
            }
        }
    });

    Ok(())
}

#[tauri::command]
fn serial_close(state: tauri::State<'_, SharedPort>) -> Result<(), String> {
    let mut guard = state
        .lock()
        .map_err(|error| error.to_string())?;
    *guard = None;
    Ok(())
}

#[tauri::command]
fn serial_write(
    text: String,
    state: tauri::State<'_, SharedPort>,
) -> Result<(), String> {
    let mut guard = state
        .lock()
        .map_err(|error| error.to_string())?;
    let port = guard
        .as_mut()
        .ok_or_else(|| "Serial port is not open".to_string())?;

    let message = if text.ends_with('\n') {
        text
    } else {
        format!("{text}\n")
    };
    port.write_all(message.as_bytes())
        .map_err(|error| error.to_string())?;
    port.flush()
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn metar_fetch(icao: String) -> Result<serde_json::Value, String> {
    let code = icao.trim().to_uppercase();
    if code.len() != 4 {
        return Err("ICAO кодът трябва да е точно 4 символа".to_string());
    }

    let url = format!(
        "https://aviationweather.gov/api/data/metar?ids={}&format=json",
        code
    );
    let response = reqwest::Client::new()
        .get(&url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|error| error.to_string())?;

    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }

    response
        .json::<serde_json::Value>()
        .await
        .map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        .manage(Arc::new(Mutex::new(None)) as SharedPort)
        .invoke_handler(tauri::generate_handler![
            serial_list,
            serial_open,
            serial_close,
            serial_write,
            metar_fetch
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sensor Observatory");
}
