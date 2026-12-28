pub mod audio;
pub mod audio_mute;
pub mod native_capture;
pub mod backup;
pub mod diagnostics;
pub mod export;
pub mod paste;
pub mod permissions;
pub mod shortcuts;
pub mod storage;
// Also holds upstream's update installer, which this app never calls.
#[allow(dead_code)]
pub mod system;
pub mod tray;
pub mod webdav;
pub mod window;
// Upstream's updater. Nothing here registers or calls it; kept so upstream changes still merge.
#[allow(dead_code)]
pub mod update_notification;
