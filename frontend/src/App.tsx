import {
  Activity,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { pages } from "./pages";
import { loadGuidance } from "./framework/protocol-description";
import type { RoleDescriptor } from "./framework/page";
import RoleGuidance from "./framework/RoleGuidance";
import { apiRequest } from "./framework/role-api";
import {
  roleFromSearch,
  roleKindLabel,
  roleNavigationItems,
  roleStatusDisplay,
  roleUrl,
} from "./framework/role-navigation";

function validCatalog(value: unknown): value is RoleDescriptor[] {
  return (
    Array.isArray(value) &&
    value.length === Object.keys(pages).length &&
    new Set(value.map((row) => row?.role_id)).size === value.length &&
    value.every(
      (row) =>
        row &&
        typeof row.role_id === "string" &&
        row.page === row.role_id &&
        Object.hasOwn(pages, row.page) &&
        typeof row.name === "string" &&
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

export default function App() {
  const [protocols, setProtocols] = useState<RoleDescriptor[]>([]);
  const [selectedId, setSelectedId] = useState(() =>
    roleFromSearch(window.location.search),
  );
  const [connectionError, setConnectionError] = useState("");
  const [loaded, setLoaded] = useState(false);

  const sequence = useRef(0);
  const loading = useRef(false);
  const refresh = useCallback(async (force = true) => {
    if (loading.current && !force) return;
    loading.current = true;
    const ticket = ++sequence.current;
    try {
      const value = await apiRequest<unknown>("/api/protocols");
      if (ticket !== sequence.current) return;
      if (!validCatalog(value))
        throw new Error("管理服务返回了无效的角色目录。");
      void loadGuidance(value[0].version).catch(() => {});
      setProtocols(value);
      setConnectionError("");
    } catch (error) {
      if (ticket === sequence.current)
        setConnectionError((error as Error).message);
    } finally {
      if (ticket === sequence.current) {
        loading.current = false;
        setLoaded(true);
      }
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => void refresh(false), 2000);
    const focus = () => void refresh();
    window.addEventListener("focus", focus);
    return () => {
      sequence.current++;
      window.clearInterval(timer);
      window.removeEventListener("focus", focus);
    };
  }, [refresh]);

  useEffect(() => {
    const onHistory = () =>
      setSelectedId(roleFromSearch(window.location.search));
    window.addEventListener("popstate", onHistory);
    return () => window.removeEventListener("popstate", onHistory);
  }, []);

  const navigation = useMemo(
    () => roleNavigationItems(protocols, ""),
    [protocols],
  );
  const selected =
    navigation.find((role) => role.role_id === selectedId) ??
    null;
  const activeCount = navigation.filter((role) =>
    ["running", "sending"].includes(role.status),
  ).length;
  const selectedState = selected
    ? roleStatusDisplay(selected.status, Boolean(selected.error))
    : null;

  function show(role: string) {
    const url = roleUrl(window.location.href, role);
    window.history.pushState({}, "", url);
    setSelectedId(role);
  }

  return (
    <div className="app-shell">
      <a className="skip-workspace" href="#workspace">
        跳到工作区
      </a>
      <aside className="sidebar" aria-label="协议角色">
        <div className="brand">
          <span className="brand-mark" aria-hidden="true">PTL</span>
          <div className="brand-text">
            <strong>Protocol Target Lab</strong>
            <span className="brand-sub">
              {[
                ...new Set(protocols.map((p) => p.protocol.toUpperCase())),
              ].join(" · ") || "WORKBENCH"}
            </span>
          </div>
        </div>
        <div className="sidebar-section">
          <span>协议角色</span>
          {activeCount > 0 ? (
            <span className="sidebar-count active">{activeCount} 运行中</span>
          ) : (
            <span className="sidebar-count">{navigation.length}</span>
          )}
        </div>
        <nav className="protocol-navigation" aria-label="已发布角色">
          {navigation.map((role) => {
            const state = roleStatusDisplay(role.status, Boolean(role.error));
            return (
              <button
                type="button"
                key={role.role_id}
                className={`protocol-workspace-button is-${state.tone} ${selected?.role_id === role.role_id ? "selected" : ""}`}
                aria-current={selected?.role_id === role.role_id ? "page" : undefined}
                onClick={() => show(role.role_id)}
              >
                <span className={`status-dot is-${state.tone}`} aria-hidden="true" />
                <span className="protocol-nav-main">
                  <span className="protocol-nav-name">{role.name}</span>
                  <span className="protocol-nav-meta">
                    <span className="protocol-role-kind">{roleKindLabel(role.role)}</span>
                    <span className="protocol-nav-sep" aria-hidden="true">·</span>
                    <span className={`protocol-nav-state is-${state.tone}`}>{state.label}</span>
                  </span>
                </span>
                {role.error && (
                  <span className="protocol-nav-warning" title={role.error}>
                    !
                  </span>
                )}
              </button>
            );
          })}
        </nav>
        <div className="sidebar-footer">
          {loaded && !protocols.length && !connectionError && (
            <span className="sidebar-loading">正在读取角色目录…</span>
          )}
          <span>仅在受控测试网络使用。</span>
        </div>
      </aside>

      <main className="workspace" id="workspace">
        {connectionError && (
          <p className="banner error" role="alert">
            无法同步角色目录：{connectionError}
          </p>
        )}
        {!loaded && !connectionError && (
          <p className="muted">正在读取角色目录…</p>
        )}
        {loaded && !connectionError && !selected && (
          <p className="banner error" role="alert">该角色未发布，请从导航中选择角色。</p>
        )}
        {selected && selectedState && (
          <>
            <header className="page-header">
              <div>
                <span className="eyebrow">
                  {selected.protocol} · {selected.role}
                </span>
                <h1>{selected.name}</h1>
              </div>
              <span className={`subtle-pill is-${selectedState.tone}`}>
                <span className={`status-dot is-${selectedState.tone}`} aria-hidden="true" />
                {selectedState.label}
              </span>
            </header>
            {selected.error && (
              <p className="banner error" role="alert">
                {selected.error}
              </p>
            )}
            {navigation.map((descriptor) => {
              const Page = pages[descriptor.page];
              return (
                <Activity
                  key={descriptor.role_id}
                  mode={selected.role_id === descriptor.role_id ? "visible" : "hidden"}
                >
                  <Page
                    descriptor={descriptor}
                    disconnected={Boolean(connectionError)}
                    onRefresh={refresh}
                  />
                </Activity>
              );
            })}
            <RoleGuidance
              key={selected.role_id + selected.version}
              role={selected.role_id}
            />
          </>
        )}
      </main>
    </div>
  );
}
