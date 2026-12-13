# Sensor Observatory Tauri

Windows Tauri application preserving the original HTML/CSS/JavaScript
PIC16F18325 observatory design.

## Development

```powershell
npm install
npm run tauri dev
```

## Windows build

```powershell
npm run tauri build
```

## Serial protocol

- CP2102 USB-UART
- 115200 baud
- 8 data bits
- no parity
- 1 stop bit
