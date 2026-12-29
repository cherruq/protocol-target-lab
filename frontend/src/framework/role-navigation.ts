import { defaultRole } from "../product.ts";

const names = new Intl.Collator("en", { sensitivity: "accent", numeric: true });

export function roleFromSearch(search: string): string {
  const query = new URLSearchParams(search);
  if (query.has("protocol") || query.getAll("role_id").length > 1) return "";
  return query.get("role_id") ?? defaultRole;
}

export function roleUrl(href: string, id: string): URL {
  const url = new URL(href);
  url.searchParams.delete("protocol");
  if (id === defaultRole) url.searchParams.delete("role_id");
  else url.searchParams.set("role_id", id);
  return url;
}

export type StatusTone =
  | "running"
  | "transition"
  | "ready"
  | "stopped"
  | "error";

export function roleKindLabel(kind: string): string {
  switch (kind) {
    case "service":
      return "服务端";
    case "client":
      return "客户端";
    case "peer":
      return "对等端";
    default:
      return kind;
  }
}

export function roleStatusDisplay(
  status: string,
  hasError = false,
): { tone: StatusTone; label: string } {
  switch (status) {
    case "running":
      return { tone: "running", label: "运行中" };
    case "sending":
      return { tone: "running", label: "发送中" };
    case "starting":
      return { tone: "transition", label: "启动中" };
    case "stopping":
      return { tone: "transition", label: "停止中" };
    case "checking":
      return { tone: "transition", label: "检测中" };
    case "ready":
      return hasError
        ? { tone: "error", label: "异常" }
        : { tone: "ready", label: "空闲" };
    case "stopped":
      return { tone: "stopped", label: "已停止" };
    case "unavailable":
    case "environment-unavailable":
      return { tone: "error", label: "不可用" };
    case "error":
      return { tone: "error", label: "异常" };
    default:
      return hasError
        ? { tone: "error", label: status || "异常" }
        : { tone: "stopped", label: status || "未知" };
  }
}

export function roleNavigationItems<
  T extends {
    role_id: string;
    name: string;
    protocol?: string;
    implementation?: string | null;
  },
>(protocols: readonly T[], search: string): T[] {
  const query = search.trim().toLocaleLowerCase();
  return protocols
    .filter(
      (protocol) =>
        !query ||
        [
          protocol.name,
          protocol.role_id,
          protocol.protocol,
          protocol.implementation,
        ].some(
          (value) =>
            typeof value === "string" &&
            value.toLocaleLowerCase().includes(query),
        ),
    )
    .sort(
      (a, b) =>
        names.compare(a.name, b.name) || names.compare(a.role_id, b.role_id),
    );
}
