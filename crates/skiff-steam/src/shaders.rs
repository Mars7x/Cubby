//! Steam’s portable Vulkan pipeline collections.

use crate::{Error, Result, Session};

/// Look up Valve's hardware-independent Vulkan pipeline collection for an app.
pub fn pipeline_manifest(session: &Session, app: u32) -> Result<Option<u64>> {
    #[derive(Clone, PartialEq, prost::Message)]
    struct Request {
        #[prost(uint32, tag = "1")]
        app: u32,
        #[prost(string, tag = "2")]
        gpu: String,
        #[prost(string, tag = "3")]
        driver: String,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    struct Reply {
        #[prost(uint64, tag = "1")]
        manifest: u64,
        #[prost(uint64, tag = "2")]
        bytes: u64,
        #[prost(uint64, tag = "3")]
        bucket: u64,
    }
    let reply: Result<Reply> = session.connection.call(
        "Shader.GetBucketManifest#1",
        &Request {
            app,
            gpu: "SteamSwarm".into(),
            driver: "G7:VulkanPipelinesV6".into(),
        },
        true,
    );
    match reply {
        Ok(value) => Ok((value.manifest != 0).then_some(value.manifest)),
        Err(Error::Refused { result: 42, .. }) => Ok(None),
        Err(e) => Err(e),
    }
}
