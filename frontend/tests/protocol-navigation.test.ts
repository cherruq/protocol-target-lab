import assert from "node:assert/strict";
import { test } from "node:test";
import { protocolFromSearch, protocolNavigationItems, protocolUrl } from "../src/protocol-navigation.ts";

test("workspace links round-trip without rewriting other URL parameters", () => {
  const base = "http://localhost/lab/?view=compact#details";
  const dns = protocolUrl(base, "dns-server");
  assert.equal(dns.href, "http://localhost/lab/?view=compact&protocol=dns-server#details");
  assert.equal(protocolFromSearch(dns.search), "dns-server");
  assert.equal(protocolUrl(dns.href, "http-server").href, base);
  assert.equal(protocolFromSearch("?protocol="), "http-server");
});

test("navigation sorts display names without case and preserves the original catalog", () => {
  const protocols = [{ id: "z", name: "http" }, { id: "a", name: "BFD" }, { id: "b", name: "arp" }];
  assert.deepEqual(protocolNavigationItems(protocols, "").map((p) => p.name), ["arp", "BFD", "http"]);
  assert.equal(protocols[0].name, "http");
});
test("search accepts mixed-case names and protocol IDs, trims spaces and returns no matches", () => {
  const protocols = [{ id: "iec101", name: "IEC 101" }, { id: "dns", name: "DNS" }];
  assert.deepEqual(protocolNavigationItems(protocols, "  iEc101 "), [protocols[0]]);
  assert.deepEqual(protocolNavigationItems(protocols, "dNs"), [protocols[1]]);
  assert.deepEqual(protocolNavigationItems(protocols, "missing"), []);
  assert.equal(protocolNavigationItems(protocols, "   ").length, 2);
});

test("protocol search keeps independent roles and accepts their public IDs", () => {
  const items = [
    { id: "http-server", name: "HTTP Server" },
    { id: "http-client", name: "HTTP Client" },
    { id: "bfd-peer", name: "BFD Peer" },
    { id: "arp-client", name: "ARP Client" },
  ];
  assert.deepEqual(protocolNavigationItems(items, "HTTP").map(item => item.id),
    ["http-client", "http-server"]);
  assert.deepEqual(protocolNavigationItems(items, "bfd-peer"), [items[2]]);
  assert.deepEqual(protocolNavigationItems(items, "ARP Client"), [items[3]]);
});
