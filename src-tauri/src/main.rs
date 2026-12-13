#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serialport::SerialPort;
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
fn serial_read(state: tauri::State<'_, SharedPort>) -> Result<String, String> {
    let mut guard = state
        .lock()
        .map_err(|error| error.to_string())?;
    let port = guard
        .as_mut()
        .ok_or_else(|| "Serial port is not open".to_string())?;
    let mut buffer = [0u8; 1024];
    match port.read(&mut buffer) {
        Ok(count) if count > 0 =>
            Ok(String::from_utf8_lossy(&buffer[..count]).into_owned()),
        Ok(_) => Ok(String::new()),
        Err(ref error) if error.kind() == std::io::ErrorKind::TimedOut =>
            Ok(String::new()),
        Err(error) => Err(error.to_string()),
    }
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
            serial_read,
            metar_fetch
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sensor Observatory");
}
