# Windows direct capture (alpha)

Local dictation with live captions uses the non-virtual system default input when the native backend can identify it unambiguously. Rust feeds the existing local stream and sends the window block counts, RMS and trailing quiet status. The direct path has no browser noise suppression, PCM archive or batch retry. Text-only history and configured polishing still work.

Explicit WebView2 microphones use exact browser selection. Missing selections fail visibly. Other modes, selected-text actions, audio retention with history enabled, unavailable streams and recoverable setup failures before audio use browser capture. Permission denial, device loss and failed drain cancel the run.

## Runtime rollback

In the main window's developer console, run the following to use browser capture for subsequent recordings.

```js
localStorage.setItem('sayit.windowsDirectCapture', 'off')
```

Restore automatic routing with `localStorage.removeItem('sayit.windowsDirectCapture')`. The setting persists across restarts. Neither command changes an active recording or the selected device.
