//! The owner can opt into reloading first-party assets from a trusted checkout.
//! Only the exact routes below are served. Guests and vendor files stay embedded.
use super::{response, Reply};
use anyhow::{ensure, Context, Result};
use hyper::{body::Bytes, StatusCode};
use std::path::{Path, PathBuf};

macro_rules! assets {
    ($($file:literal),+ $(,)?) => {
        &[$(($file, include_bytes!(concat!("../../../../docs/aether/", $file)))),+]
    };
}

const FILES: &[(&str, &[u8])] = assets![
    "index.html",
    "world.css",
    "copy.js",
    "release.js",
    "models.js",
    "characters.js",
    "room.js",
    "studio.js",
    "proposal.js",
    "calls.js",
    "circuit.js",
    "evolution.js",
    "world.js",
    "crew.js",
    "board.js",
    "workspace.js",
    "markdown.js",
    "scene.js",
    "materials.js",
    "vendor/marked.esm.js",
    "vendor/three.module.min.js",
    "vendor/three.core.min.js",
    "vendor/THREE-LICENSE",
];

pub(super) fn live_directory() -> Result<PathBuf> {
    let root = super::library::checkout()
        .context("--live-assets requires a trusted Clelie checkout. Set CLELIE_LIBRARY_ROOT to its absolute path.")?
        .canonicalize()?;
    let dir = root.join("docs/aether");
    ensure!(
        dir.canonicalize()? == dir && dir.join("index.html").is_file(),
        "Expected a local docs/aether directory in the trusted checkout."
    );
    Ok(dir)
}

pub(super) async fn get(path: &str, live: Option<&Path>) -> Option<Reply> {
    if path == "LICENSE" {
        return Some(response(
            StatusCode::OK,
            "text/plain; charset=utf-8",
            Bytes::from_static(include_bytes!("../../../../LICENSE")),
        ));
    }
    let name = match path {
        "" => "index.html",
        "index.html" => return None,
        other => other,
    };
    let &(file, embedded) = FILES.iter().find(|(file, _)| *file == name)?;
    let mime = match file {
        "index.html" => "text/html; charset=utf-8",
        "world.css" => "text/css",
        "vendor/THREE-LICENSE" => "text/plain",
        _ => "text/javascript",
    };
    let body = if let Some(dir) = live.filter(|_| !file.starts_with("vendor/")) {
        // Use the manifest entry, never a request path. Don't silently mix
        // different builds if an editor removes a file or swaps in a link.
        let source = dir.join(file);
        if tokio::fs::canonicalize(&source).await.ok()? != source
            || !tokio::fs::symlink_metadata(&source).await.ok()?.is_file()
        {
            return None;
        }
        Bytes::from(tokio::fs::read(source).await.ok()?)
    } else {
        Bytes::from_static(embedded)
    };
    Some(response(StatusCode::OK, mime, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    async fn body(reply: Reply) -> Bytes {
        reply.into_body().collect().await.unwrap().to_bytes()
    }

    #[tokio::test]
    async fn refresh_reads_only_manifest_files_and_preserves_embedded_build() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        assert_eq!(
            body(get("LICENSE", Some(&dir)).await.unwrap()).await,
            &include_bytes!("../../../../LICENSE")[..]
        );
        for text in ["first", "edited"] {
            std::fs::write(dir.join("scene.js"), text).unwrap();
            let reply = get("scene.js", Some(&dir)).await.unwrap();
            assert_eq!(reply.headers()["content-type"], "text/javascript");
            assert_eq!(body(reply).await, text);
        }
        assert_eq!(
            body(get("scene.js", None).await.unwrap()).await,
            &include_bytes!("../../../../docs/aether/scene.js")[..]
        );
        std::fs::write(dir.join("index.html"), "local").unwrap();
        assert_eq!(body(get("", Some(&dir)).await.unwrap()).await, "local");
        assert!(get("vendor/three.core.min.js", Some(&dir)).await.is_some());
        std::fs::write(dir.join("private.js"), "private").unwrap();
        std::fs::remove_file(dir.join("index.html")).unwrap();
        for name in ["private.js", "../scene.js", "world.css", "board", ""] {
            assert!(get(name, Some(&dir)).await.is_none());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("private.js"), dir.join("world.js")).unwrap();
            assert!(get("world.js", Some(&dir)).await.is_none());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
