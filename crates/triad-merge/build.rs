//! Puts the app icon into the Windows programs. Other targets have no resources.

use embed_resource::CompilationResult;

const RESOURCE: &str = "triad.rc";
const ICON: &str = "../../images/triad.ico";

fn main() -> Result<(), CompilationResult> {
    for input in [RESOURCE, ICON] {
        println!("cargo::rerun-if-changed={input}");
    }
    embed_resource::compile(RESOURCE, embed_resource::NONE).manifest_required()
}
