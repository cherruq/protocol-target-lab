const names = new Intl.Collator("en", { sensitivity: "accent", numeric: true });

export const defaultProtocol = "http-server";

export function protocolFromSearch(search: string): string {
  return new URLSearchParams(search).get("protocol") || defaultProtocol;
}

export function protocolUrl(href: string, id: string): URL {
  const url = new URL(href);
  if (id === defaultProtocol) url.searchParams.delete("protocol");
  else url.searchParams.set("protocol", id);
  return url;
}

export function protocolNavigationItems<T extends { id: string; name: string }>(
  protocols: readonly T[],
  search: string,
): T[] {
  const query = search.trim().toLocaleLowerCase();
  return protocols
    .filter((protocol) =>
      !query || [protocol.name, protocol.id].some((value) => value.toLocaleLowerCase().includes(query)),
    )
    .sort((a, b) => names.compare(a.name, b.name) || names.compare(a.id, b.id));
}
