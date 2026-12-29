import assert from "node:assert/strict";
import { test } from "node:test";
import { isValidRoleCatalog } from "../src/framework/page.ts";
import {
  roleFromSearch,
  roleKindLabel,
  roleNavigationItems,
  roleStatusDisplay,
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

test("protocol search filters by protocol and implementation, handles null, and preserves deterministic order", () => {
  const items = [
    {
      role_id: "pop_server",
      name: "POP3 Server",
      protocol: "mail",
      implementation: "Dovecot 2.3.21.1",
    },
    {
      role_id: "imap_server",
      name: "IMAP Server",
      protocol: "mail",
      implementation: "Dovecot 2.3.21.1",
    },
    {
      role_id: "bfd_peer",
      name: "BFD Peer",
      protocol: "bfd",
      implementation: "BIRD 2.16.1",
    },
    {
      role_id: "modbus_server",
      name: "Modbus Server",
      protocol: "modbus",
      implementation: "pymodbus 3.13.1",
    },
    {
      role_id: "test_counter",
      name: "Counter",
      protocol: "counter",
      implementation: null,
    },
  ];
  assert.deepEqual(
    roleNavigationItems(items, "mail").map((item) => item.role_id),
    ["imap_server", "pop_server"],
  );
  assert.deepEqual(
    roleNavigationItems(items, "MODBUS").map((item) => item.role_id),
    ["modbus_server"],
  );
  assert.deepEqual(
    roleNavigationItems(items, "dovecot").map((item) => item.role_id),
    ["imap_server", "pop_server"],
  );
  assert.deepEqual(
    roleNavigationItems(items, "BIRD").map((item) => item.role_id),
    ["bfd_peer"],
  );
  assert.deepEqual(
    roleNavigationItems(items, "pymodbus").map((item) => item.role_id),
    ["modbus_server"],
  );
  assert.deepEqual(
    roleNavigationItems(items, "counter").map((item) => item.role_id),
    ["test_counter"],
  );
  assert.deepEqual(roleNavigationItems(items, "null"), []);
  assert.deepEqual(
    roleNavigationItems(items, "").map((item) => item.role_id),
    ["bfd_peer", "test_counter", "imap_server", "modbus_server", "pop_server"],
  );
});

test("role status and kind labels distinguish running services from ready clients and stopped targets", () => {
  assert.deepEqual(roleStatusDisplay("running"), { tone: "running", label: "运行中" });
  assert.deepEqual(roleStatusDisplay("sending"), { tone: "running", label: "发送中" });
  assert.deepEqual(roleStatusDisplay("starting"), { tone: "transition", label: "启动中" });
  assert.deepEqual(roleStatusDisplay("ready"), { tone: "ready", label: "空闲" });
  assert.deepEqual(roleStatusDisplay("stopped"), { tone: "stopped", label: "已停止" });
  assert.deepEqual(roleStatusDisplay("environment-unavailable"), { tone: "error", label: "不可用" });
  assert.equal(roleKindLabel("service"), "服务端");
  assert.equal(roleKindLabel("client"), "客户端");
  assert.equal(roleKindLabel("peer"), "对等端");
});

test("role catalog validation accepts string or null implementation and rejects empty or wrong types", () => {
  const registered = { http_server: true, test_counter: true };
  const base = [
    {
      role_id: "http_server",
      protocol: "http",
      role: "service",
      page: "http_server",
      name: "HTTP Server",
      implementation: "Python 标准库自实现",
      available: true,
      status: "ready",
      error: null,
      version: "0.24.0",
      session_id: "s1",
      workspace: null,
    },
    {
      role_id: "test_counter",
      protocol: "counter",
      role: "peer",
      page: "test_counter",
      name: "Counter",
      implementation: null,
      available: true,
      status: "ready",
      error: null,
      version: "0.24.0",
      session_id: "s1",
      workspace: null,
    },
  ];
  assert.equal(isValidRoleCatalog(base, registered), true);
  for (const invalid of ["", "   ", " leading", "trailing ", undefined, 123]) {
    assert.equal(
      isValidRoleCatalog(
        [{ ...base[0], implementation: invalid }, base[1]],
        registered,
      ),
      false,
    );
  }
});
