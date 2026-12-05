//! Record sizes the host code relies on. `a02` checks each against
//! `[[world_v1.records]]`, and checks the TOML offset tables themselves.

/// Size, alignment and version of one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordLayout {
    /// Record name in the ABI TOML.
    pub name: &'static str,
    /// Record version.
    pub version: u16,
    /// Fixed-part size.
    pub size: usize,
    /// Required alignment.
    pub align: usize,
    /// Whether a variable tail follows.
    pub variable: bool,
}

const fn rec(
    name: &'static str,
    version: u16,
    size: usize,
    align: usize,
    variable: bool,
) -> RecordLayout {
    RecordLayout {
        name,
        version,
        size,
        align,
        variable,
    }
}

/// Common header.
pub const HEADER: RecordLayout = rec("Header", 0, 8, 4, false);
/// Variable-length output result.
pub const RESULT_RECORD: RecordLayout = rec("ResultRecord", 1, 24, 4, false);
/// `host_capability_query` output.
pub const CAPABILITY_INFO: RecordLayout = rec("CapabilityInfo", 1, 24, 4, false);
/// `host_surface_info` output.
pub const SURFACE_INFO: RecordLayout = rec("SurfaceInfo", 1, 24, 4, false);
/// `host_input_poll` buffer header.
pub const INPUT_SNAPSHOT: RecordLayout = rec("InputSnapshot", 1, 16, 8, true);
/// One input event.
pub const INPUT_EVENT: RecordLayout = rec("InputEvent", 1, 32, 8, false);
/// Mesh descriptor.
pub const MESH_DESC: RecordLayout = rec("MeshDesc", 1, 24, 4, true);
/// Texture descriptor.
pub const TEXTURE_DESC: RecordLayout = rec("TextureDesc", 1, 24, 4, true);
/// Material descriptor.
pub const MATERIAL_DESC: RecordLayout = rec("MaterialDesc", 1, 24, 4, false);
/// RenderPacket header (O3 candidate).
pub const RENDER_PACKET: RecordLayout = rec("RenderPacket", 1, 184, 8, true);
/// One render item.
pub const RENDER_ITEM: RecordLayout = rec("RenderItem", 1, 48, 4, false);
/// One light.
pub const RENDER_LIGHT: RecordLayout = rec("RenderLight", 1, 32, 4, false);
/// Character move request.
pub const MOVE_CHARACTER_REQUEST: RecordLayout = rec("MoveCharacterRequest", 1, 64, 8, false);
/// Character move result.
pub const MOVE_CHARACTER_RESULT: RecordLayout = rec("MoveCharacterResult", 1, 56, 8, false);
/// Raycast request.
pub const RAYCAST_REQUEST: RecordLayout = rec("RaycastRequest", 1, 64, 8, false);
/// Raycast result.
pub const RAYCAST_RESULT: RecordLayout = rec("RaycastResult", 1, 32, 4, false);

/// Every record, in ABI TOML order.
pub const ALL: [RecordLayout; 16] = [
    HEADER,
    RESULT_RECORD,
    CAPABILITY_INFO,
    SURFACE_INFO,
    INPUT_SNAPSHOT,
    INPUT_EVENT,
    MESH_DESC,
    TEXTURE_DESC,
    MATERIAL_DESC,
    RENDER_PACKET,
    RENDER_ITEM,
    RENDER_LIGHT,
    MOVE_CHARACTER_REQUEST,
    MOVE_CHARACTER_RESULT,
    RAYCAST_REQUEST,
    RAYCAST_RESULT,
];
