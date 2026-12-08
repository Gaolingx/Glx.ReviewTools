use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub brand: String,
    pub project_date: String,
    pub folder_path: String,
    pub created_at: String,
    pub version_count: i64,
    pub latest_version: Option<VersionSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionSummary {
    pub id: String,
    pub project_id: String,
    pub version_no: i64,
    pub label: String,
    pub note: String,
    pub status: String,
    pub created_at: String,
    pub file_count: i64,
    pub total_bytes: i64,
    pub comment_count: i64,
    pub delivered: bool,
    pub assigned_devices: Vec<AssignedDevice>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssignedDevice {
    pub device_id: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionFile {
    pub id: String,
    pub version_id: String,
    pub rel_path: String,
    pub name: String,
    pub mime: String,
    pub kind: String,
    pub previewable: bool,
    pub size: i64,
    pub sha256: String,
    pub review_status: String,
    pub decisions: Vec<FileDecision>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileDecision {
    pub device_id: String,
    pub device_name: String,
    pub decision: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comment {
    pub id: String,
    pub version_id: String,
    pub file_id: String,
    pub device_id: Option<String>,
    pub author_name: String,
    pub author_role: String,
    pub body: String,
    pub timecode_ms: Option<i64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionDetail {
    pub version: VersionSummary,
    pub project: Project,
    pub files: Vec<VersionFile>,
    pub comments: Vec<Comment>,
    pub siblings: Vec<VersionSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub platform: String,
    pub status: String,
    pub can_download: bool,
    pub host: Option<String>,
    pub port: Option<i64>,
    pub receive_root: Option<String>,
    pub created_at: String,
    pub authorized_at: Option<String>,
    pub last_seen_at: Option<String>,
    pub online: bool,
    pub assigned_version_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Delivery {
    pub id: String,
    pub version_id: String,
    pub version_label: String,
    pub project_id: String,
    pub project_name: String,
    pub device_id: String,
    pub device_name: String,
    pub status: String,
    pub total_bytes: i64,
    pub transferred_bytes: i64,
    pub target_path: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub files: Vec<DeliveryFile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeliveryFile {
    pub id: String,
    pub file_id: String,
    pub rel_path: String,
    pub size: i64,
    pub sha256: String,
    pub transferred_bytes: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceInfo {
    pub path: String,
    pub name: String,
    pub store_path: String,
    pub project_count: i64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FsListing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<FsEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredReceiver {
    pub device_id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairingInfo {
    pub code: String,
    pub expires_at: String,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatus {
    pub server_id: String,
    pub host_name: String,
    pub port: u16,
    pub lan_urls: Vec<String>,
    pub review_url: Option<String>,
    pub workspace: Option<WorkspaceInfo>,
    pub pairing: Option<PairingInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionItemInput {
    pub path: String,
    #[serde(default)]
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedFile {
    pub source_path: String,
    pub rel_path: String,
    pub name: String,
    pub mime: String,
    pub kind: String,
    pub previewable: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionPlan {
    pub files: Vec<PlannedFile>,
    pub total_bytes: u64,
    pub file_count: usize,
    pub skipped: Vec<String>,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionFileInput {
    pub source_path: String,
    pub rel_path: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateVersionRequest {
    pub items: Vec<VersionItemInput>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub reviewer_device_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateProjectRequest {
    pub project_date: String,
    pub brand: String,
    pub name: String,
    #[serde(default)]
    pub on_conflict: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AdoptProjectRequest {
    pub folder_path: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SetWorkspaceRequest {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JoinRequest {
    pub code: String,
    pub device_name: String,
    #[serde(default)]
    pub platform: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CommentRequest {
    pub body: String,
    #[serde(default)]
    pub timecode_ms: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DecisionRequest {
    pub decision: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateDeviceRequest {
    pub name: Option<String>,
    pub can_download: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectReceiverRequest {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub creator_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateDeliveryRequest {
    pub version_id: String,
    pub device_id: String,
}
