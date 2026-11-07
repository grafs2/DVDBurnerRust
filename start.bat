@echo off
rem DVDBurnerRust starten.
rem   start.bat                    -> App (GUI) starten, z. B. per Doppelklick
rem   start.bat drives             -> Kommandozeile: alle Argumente gehen an `burner`
rem   start.bat dvd --title Ferien -o ferien.iso "C:\Videos\*.mp4"
rem   start.bat burn --drive D: --verify ferien.iso
rem Der erste Build der App dauert einige Minuten.

setlocal
cd /d "%~dp0"

if "%~1"=="" (
    echo DVDBurner wird gestartet ...
    cargo run -q -p burner-gui
    if errorlevel 1 pause
    exit /b 0
)

cargo run -q -p burner-cli -- %*
exit /b %ERRORLEVEL%
