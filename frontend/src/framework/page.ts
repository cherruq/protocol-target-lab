export type RoleDescriptor = {
  role_id: string;
  protocol: string;
  role: "service" | "client" | "peer";
  page: string;
  name: string;
  available: boolean;
  status: string;
  error: string | null;
  version: string;
  session_id: string;
  workspace: unknown;
};

export type PageProps = {
  descriptor: RoleDescriptor;
  disconnected: boolean;
  onRefresh: () => Promise<void>;
};
