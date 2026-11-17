@echo off
rem DVDBurnie-GUI (Tauri) starten. Der erste Build dauert einige Minuten.
rem Optional Videos/Ordner als Argumente: start-gui.bat "C:\Videos\Ferien"
cd /d "%~dp0"
cargo run -q -p burner-gui -- %*
if errorlevel 1 pause
