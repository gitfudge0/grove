//! Shared handoff for both native artifact lists. Keep the collection in place while opening.
use crate::entities::toast::ToastState;
use gpui::{App, AppContext as _, Entity};
use grove_core::artifacts::{Artifact, OpenDocument};

pub(crate) fn open_artifact(artifact: Artifact, toast: Entity<ToastState>, cx: &mut App) {
    let reduced = cx.reduce_motion();
    let theme = super::inline_html::browser_report_script();
    let target = cx.background_spawn(async move {
        let path = match artifact.open_document()? {
            OpenDocument::Local(path) => path,
            OpenDocument::Html(source) => {
                let mut html = super::inline_html::sandboxed(&source, reduced);
                if super::inline_html::integrated_report(&source) {
                    html.push_str("<script>");
                    html.push_str(&theme);
                    html.push_str("</script>");
                }
                html.push_str(
                    "<script>window.dispatchEvent(new Event('grove:activate-view'));</script>",
                );
                // Use a content-addressed private export so repeated clicks reuse the same file.
                let root = grove_core::storage::config_dir()
                    .map_err(|e| e.to_string())?
                    .join("artifact-exports");
                std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                let path = root.join(format!(
                    "{}.html",
                    grove_core::visuals::digest(html.as_bytes())
                ));
                grove_core::storage::write_atomic_private(&path, html.as_bytes())
                    .map_err(|e| e.to_string())?;
                path
            }
        };
        let html = crate::platform::inline_html::is_html_path(&path);
        let url = gpui::http_client::Url::from_file_path(path)
            .map_err(|()| "Invalid artifact path".to_owned())?;
        Ok::<_, String>((html, url.to_string()))
    });
    cx.spawn(async move |cx| {
        let result = match target.await {
            Ok((true, url)) => crate::platform::inline_html::open_in_browser(url).await,
            Ok((false, url)) => {
                cx.update(|cx| cx.open_url(&url));
                Ok(())
            }
            Err(e) => Err(e),
        };
        if let Err(error) = result {
            let _ = toast.update(cx, |toast, cx| {
                toast.set_error(format!("Couldn't open artifact: {error}"), cx)
            });
        }
    })
    .detach();
}
