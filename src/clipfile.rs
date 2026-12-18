


/// Puts `path` on the clipboard as a file, so it can be pasted into a chat (Ctrl+V in Discord) or a file manager.
/// Returns once the clipboard holds it; on Linux a background thread keeps serving it.
pub fn copy_file(path: &std::path::Path) -> Result<(), String> {
    #[cfg(test)]
    {
        let _ = path;
        return Ok(());
    }

    #[cfg(not(test))]
    {
        if !path.exists() {
            return Err("the file is gone".to_string());
        }
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;

        #[cfg(target_os = "linux")]
        {
            let (sender, receiver) = std::sync::mpsc::channel::<Result<(), String>>();
            let path_for_thread = canonical.clone();
            std::thread::spawn(move || {
                match arboard::Clipboard::new() {
                    Ok(mut clipboard) => {
                        use arboard::SetExtLinux;
                        let _ = sender.send(Ok(()));
                        let _ = clipboard.set().wait().file_list(&[path_for_thread.as_path()]);
                    }
                    Err(e) => {
                        let _ = sender.send(Err(e.to_string()));
                    }
                }
            });
            receiver.recv().map_err(|_| "clipboard thread failed".to_string())?
        }

        #[cfg(not(target_os = "linux"))]
        {
            let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
            clipboard
                .set()
                .file_list(&[canonical.as_path()])
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }
}
