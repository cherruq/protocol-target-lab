import assert from "node:assert/strict";
import { test } from "node:test";
import {
  roleFromSearch,
  roleNavigationItems,
  roleUrl,
} from "../src/framework/role-navigation.ts";

test("workspace links round-trip without rewriting other URL parameters", () => {
  const base = "http://localhost/lab/?view=compact#details";
  const client = roleUrl(base, "http_client");
  assert.equal(
    client.href,
    "http://localhost/lab/?view=compact&role_id=http_client#details",
  );
  assert.equal(roleFromSearch(client.search), "http_client");
  assert.equal(roleUrl(client.href, "http_server").href, base);
  assert.equal(roleFromSearch("?role_id="), "");
  assert.equal(roleFromSearch("?protocol=legacy"), "");
  assert.equal(roleFromSearch("?role_id=a&role_id=b"), "");
  assert.equal(roleFromSearch(""), "http_server");
});

test("navigation sorts display names without case and preserves the original catalog", () => {
  const protocols = [
    { role_id: "z", name: "http" },
    { role_id: "a", name: "BFD" },
    { role_id: "b", name: "alpha" },
  ];
  assert.deepEqual(
    roleNavigationItems(protocols, "").map((p) => p.name),
    ["alpha", "BFD", "http"],
  );
  assert.equal(protocols[0].name, "http");
});
test("search accepts mixed-case names and role IDs, trims spaces and returns no matches", () => {
  const protocols = [
    { role_id: "bfd_peer", name: "BFD Peer" },
    { role_id: "http_server", name: "HTTP Server" },
  ];
  assert.deepEqual(roleNavigationItems(protocols, "  bFd_pEeR "), [
    protocols[0],
  ]);
  assert.deepEqual(roleNavigationItems(protocols, "hTtP SeRvEr"), [
    protocols[1],
  ]);
  assert.deepEqual(roleNavigationItems(protocols, "missing"), []);
  assert.equal(roleNavigationItems(protocols, "   ").length, 2);
});

test("protocol search keeps independent roles and accepts their public IDs", () => {
  const items = [
    { role_id: "http_server", name: "HTTP Server" },
    { role_id: "http_client", name: "HTTP Client" },
    { role_id: "bfd_peer", name: "BFD Peer" },
  ];
  assert.deepEqual(
    roleNavigationItems(items, "HTTP").map((item) => item.role_id),
    ["http_client", "http_server"],
  );
  assert.deepEqual(roleNavigationItems(items, "bfd_peer"), [items[2]]);
  assert.deepEqual(roleNavigationItems(items, "HTTP Client"), [items[1]]);
});
