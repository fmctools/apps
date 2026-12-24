# Gemini AI

Interact with Google Gemini AI directly from your wrist. Select quick prompts using the touch screen or watch crown and view AI-generated answers on your watch display.

## How It Works
The CMF Watch Pro 2 sends the selected prompt over the watch's BLE app message channel. A companion bridge running on your phone, PC, Mac, or local gateway receives the message, calls Google Gemini's API, and streams the formatted response back to the watch display in chunks.

## Requirements
* **Patched firmware & App Loader** installed on your CMF Watch Pro 2.
* **Host Companion Bridge**: Because the watch has no standalone Wi-Fi/LTE network hardware and cannot make direct HTTPS POST requests with an API key, an external companion bridge (such as the provided Python BLE script or companion daemon) must be running on your connected computer, phone, or local gateway.
* **Google Gemini API Key**: Configured in the companion bridge daemon.
* **Security Notice**: Communication across the BLE channel travels unencrypted within local radio range; avoid transmitting sensitive personal credentials.
