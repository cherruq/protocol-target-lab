export type RoleDescriptor = {
  role_id: string;
  protocol: string;
  role: "service" | "client" | "peer";
  page: string;
  name: string;
  implementation: string | null;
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

export function isValidRoleCatalog(
  value: unknown,
  registeredPages: Record<string, unknown>,
): value is RoleDescriptor[] {
  return (
    Array.isArray(value) &&
    value.length === Object.keys(registeredPages).length &&
    new Set(value.map((row) => row?.role_id)).size === value.length &&
    value.every(
      (row) =>
        row &&
        typeof row.role_id === "string" &&
        row.page === row.role_id &&
        Object.hasOwn(registeredPages, row.page) &&
        typeof row.name === "string" &&
        (row.implementation === null ||
          (typeof row.implementation === "string" &&
            row.implementation.length > 0 &&
            row.implementation === row.implementation.trim())) &&
        typeof row.protocol === "string" &&
        typeof row.available === "boolean" &&
        ["service", "peer", "client"].includes(row.role) &&
        (row.error === null || typeof row.error === "string") &&
        typeof row.status === "string" &&
        typeof row.version === "string" &&
        typeof row.session_id === "string",
    )
  );
}
