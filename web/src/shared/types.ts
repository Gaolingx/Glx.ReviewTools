export interface Project {
  id: string;
  name: string;
  brand: string;
  project_date: string;
  folder_path: string;
  created_at: string;
  version_count: number;
  latest_version: VersionSummary | null;
}

export interface AssignedDevice {
  device_id: string;
  device_name: string;
}

export interface VersionSummary {
  id: string;
  project_id: string;
  version_no: number;
  label: string;
  note: string;
  status: 'submitted' | 'changes_requested' | 'approved';
  created_at: string;
  file_count: number;
  total_bytes: number;
  comment_count: number;
  delivered: boolean;
  assigned_devices: AssignedDevice[];
}

export interface FileDecision {
  device_id: string;
  device_name: string;
  decision: string;
  updated_at: string;
}

export interface VersionFile {
  id: string;
  version_id: string;
  rel_path: string;
  name: string;
  mime: string;
  kind: string;
  previewable: boolean;
  size: number;
  sha256: string;
  review_status: string;
  decisions: FileDecision[];
}

export interface Comment {
  id: string;
  version_id: string;
  file_id: string;
  device_id: string | null;
  author_name: string;
  author_role: string;
  body: string;
  timecode_ms: number | null;
  created_at: string;
}

export interface VersionDetail {
  version: VersionSummary;
  project: Project;
  files: VersionFile[];
  comments: Comment[];
  siblings: VersionSummary[];
}

export interface Device {
  id: string;
  name: string;
  kind: 'reviewer' | 'receiver';
  platform: string;
  status: 'pending' | 'authorized' | 'revoked';
  can_download: boolean;
  host: string | null;
  port: number | null;
  receive_root: string | null;
  created_at: string;
  authorized_at: string | null;
  last_seen_at: string | null;
  online: boolean;
  assigned_version_count: number;
}

export interface DeliveryFile {
  id: string;
  file_id: string;
  rel_path: string;
  size: number;
  sha256: string;
  transferred_bytes: number;
  status: string;
}

export interface Delivery {
  id: string;
  version_id: string;
  version_label: string;
  project_id: string;
  project_name: string;
  device_id: string;
  device_name: string;
  status: 'preparing' | 'transferring' | 'completed' | 'failed';
  total_bytes: number;
  transferred_bytes: number;
  target_path: string | null;
  error: string | null;
  created_at: string;
  finished_at: string | null;
  files: DeliveryFile[];
}

export interface WorkspaceInfo {
  path: string;
  name: string;
  store_path: string;
  project_count: number;
  free_bytes: number;
}

export interface FsEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
  kind: string | null;
}

export interface FsListing {
  path: string;
  parent: string | null;
  entries: FsEntry[];
}

export interface DiscoveredReceiver {
  device_id: string;
  name: string;
  host: string;
  port: number;
  app_version: string;
}

export interface PairingInfo {
  code: string;
  expires_at: string;
  urls: string[];
}

export interface ServerStatus {
  server_id: string;
  host_name: string;
  port: number;
  lan_urls: string[];
  review_url: string | null;
  workspace: WorkspaceInfo | null;
  pairing: PairingInfo | null;
}

export interface PlannedFile {
  source_path: string;
  rel_path: string;
  name: string;
  mime: string;
  kind: string;
  previewable: boolean;
  size: number;
}

export interface VersionPlan {
  files: PlannedFile[];
  total_bytes: number;
  file_count: number;
  skipped: string[];
  free_bytes: number;
}

export interface VersionItemInput {
  path: string;
  is_dir: boolean;
}

export interface ReviewTask {
  version: VersionSummary;
  project_name: string;
  project_id: string;
  my_pending_files: number;
  my_changes_requested: number;
  comment_count: number;
  is_latest: boolean;
}

export interface ReceiverSnapshot {
  device_id: string;
  name: string;
  receive_root: string;
  http_port: number;
  app_version: string;
  free_bytes: number;
  pair_requests: Array<{
    request_id: string;
    creator_name: string;
    server_id: string;
    status: string;
    created_at: string;
  }>;
  creators: Array<{
    server_id: string;
    creator_name: string;
    paired_at: string;
  }>;
  deliveries: Array<{
    id: string;
    project_name: string;
    version_label: string;
    creator_name: string;
    target_dir: string;
    total_bytes: number;
    received_bytes: number;
    status: string;
    error: string | null;
    created_at: string;
    finished_at: string | null;
    files: Array<{
      file_id: string;
      rel_path: string;
      size: number;
      received: number;
      status: string;
    }>;
  }>;
  lan_urls?: string[];
}
