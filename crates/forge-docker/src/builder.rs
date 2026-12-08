use bollard::image::BuildImageOptions;
use bollard::Docker;
use flate2::write::GzEncoder;
use flate2::Compression;
use forge_core::{ForgeError, ForgeResult};
use futures_util::StreamExt;
use tar::{Builder, Header};
use tracing::{debug, info};

/// Packs a rendered Dockerfile string into an in-memory .tar.gz Docker build context.
pub fn create_dockerfile_tarball(dockerfile_contents: &str) -> ForgeResult<Vec<u8>> {
    let bytes = dockerfile_contents.as_bytes();
    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut tar_builder = Builder::new(encoder);

    let mut header = Header::new_gnu();
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();

    tar_builder.append_data(&mut header, "Dockerfile", bytes)?;
    let encoder = tar_builder.into_inner()?;
    let compressed = encoder.finish()?;
    Ok(compressed)
}

/// Builds a Docker image from an in-memory Dockerfile tarball and tags it with image_tag.
pub async fn build_hermetic_image(
    docker: &Docker,
    image_tag: &str,
    dockerfile_contents: &str,
) -> ForgeResult<()> {
    let context_tar = create_dockerfile_tarball(dockerfile_contents)?;

    let options = BuildImageOptions {
        dockerfile: "Dockerfile",
        t: image_tag,
        rm: true,
        forcerm: true,
        ..Default::default()
    };

    info!(%image_tag, "Building hermetic benchmark image");
    let mut stream = docker.build_image(options, None, Some(context_tar.into()));

    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(info) => {
                if let Some(err) = info.error {
                    return Err(ForgeError::Docker(format!(
                        "Docker build failed for {image_tag}: {err}"
                    )));
                }
                if let Some(line) = info.stream {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        debug!(%image_tag, "{trimmed}");
                    }
                }
            }
            Err(e) => {
                return Err(ForgeError::Docker(format!(
                    "Docker build stream error for {image_tag}: {e}"
                )));
            }
        }
    }

    Ok(())
}
