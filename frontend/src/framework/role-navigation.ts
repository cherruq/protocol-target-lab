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

export function roleNavigationItems<T extends { role_id: string; name: string }>(
  protocols: readonly T[],
  search: string,
): T[] {
  const query = search.trim().toLocaleLowerCase();
  return protocols
    .filter((protocol) =>
      !query || [protocol.name, protocol.role_id].some((value) => value.toLocaleLowerCase().includes(query)),
    )
    .sort((a, b) => names.compare(a.name, b.name) || names.compare(a.role_id, b.role_id));
}
