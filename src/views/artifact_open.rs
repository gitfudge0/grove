//! Local deliverables share one destination policy across both artifact lists.
use super::file_browser::FileBrowser;
use crate::entities::toast::ToastState;
use gpui::{App, AppContext as _, Entity};
use grove_core::artifacts::{Artifact, FileOpening};

pub(crate) fn open_file(
    artifact: Artifact,
    opening: FileOpening,
    toast: Entity<ToastState>,
    cx: &mut App,
) {
    let target = cx.background_spawn(async move {
        let path = artifact.local_file()?;
        Ok::<_, String>((path, artifact))
    });
    cx.spawn(async move |cx| {
        let result = async {
            let (path, artifact) = target.await?;
            if opening == FileOpening::Preview {
                return cx.update(|cx| {
                    cx.open_window(
                        gpui::WindowOptions {
                            titlebar: Some(gpui::TitlebarOptions {
                                title: Some(artifact.title.clone().into()),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        |window, cx| {
                            let viewer = cx.new(|cx| {
                                FileBrowser::artifact(path, artifact, toast.clone(), window, cx)
                            });
                            cx.new(|cx| {
                                gpui_component::Root::new(viewer, window, cx).bordered(false)
                            })
                        },
                    )
                    .map(|_| ())
                    .map_err(|e| e.to_string())
                });
            }
            if opening == FileOpening::Browser {
                let url = gpui::http_client::Url::from_file_path(path)
                    .map_err(|()| "Invalid artifact path".to_owned())?;
                return crate::platform::inline_html::open_in_browser(url.to_string()).await;
            }
            #[cfg(all(target_os = "macos", not(test)))]
            {
                // Launch Services can wait for a slow application to accept the file.
                cx.background_spawn(async move {
                    let output = std::process::Command::new("/usr/bin/open")
                        .arg(path)
                        .output()
                        .map_err(|error| error.to_string())?;
                    if output.status.success() {
                        Ok(())
                    } else {
                        Err(format!(
                            "System open failed ({}): {}",
                            output.status,
                            String::from_utf8_lossy(&output.stderr).trim()
                        ))
                    }
                })
                .await
            }
            #[cfg(any(not(target_os = "macos"), test))]
            {
                let url = gpui::http_client::Url::from_file_path(path)
                    .map_err(|()| "Invalid artifact path".to_owned())?;
                cx.update(|cx| cx.open_url(url.as_str()));
                Ok(())
            }
        }
        .await;
        if let Err(error) = result {
            let _ = toast.update(cx, |toast, cx| {
                toast.set_error(format!("Couldn't open artifact: {error}"), cx)
            });
        }
    })
    .detach();
}
