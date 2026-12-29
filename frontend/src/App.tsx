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
import { isValidRoleCatalog, type RoleDescriptor } from "./framework/page";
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
  return isValidRoleCatalog(value, pages);
}

export default function App() {
  const [protocols, setProtocols] = useState<RoleDescriptor[]>([]);
  const [selectedId, setSelectedId] = useState(() =>
    roleFromSearch(window.location.search),
  );
  const [navQuery, setNavQuery] = useState("");
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const [connectionError, setConnectionError] = useState("");
  const [loaded, setLoaded] = useState(false);

  const sequence = useRef(0);
  const loading = useRef(false);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const mobileToggleRef = useRef<HTMLButtonElement>(null);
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
    const onHistory = () => {
      setSelectedId(roleFromSearch(window.location.search));
      setMobileNavOpen(false);
    };
    window.addEventListener("popstate", onHistory);
    return () => window.removeEventListener("popstate", onHistory);
  }, []);

  useEffect(() => {
    const media = window.matchMedia("(min-width: 901px)");
    const onChange = (event: MediaQueryListEvent) => {
      if (event.matches) setMobileNavOpen(false);
    };
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    if (!mobileNavOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing) return;
      if (event.target === searchInputRef.current && navQuery) {
        event.preventDefault();
        setNavQuery("");
        return;
      }
      setMobileNavOpen(false);
      mobileToggleRef.current?.focus();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mobileNavOpen, navQuery]);

  const allNavigation = useMemo(
    () => roleNavigationItems(protocols, ""),
    [protocols],
  );
  const visibleNavigation = useMemo(
    () => roleNavigationItems(protocols, navQuery),
    [protocols, navQuery],
  );
  const isFiltering = navQuery.trim().length > 0;
  const protocolCount = useMemo(
    () => new Set(protocols.map((p) => p.protocol)).size,
    [protocols],
  );
  const selected =
    allNavigation.find((role) => role.role_id === selectedId) ?? null;
  const activeCount = allNavigation.filter((role) =>
    ["running", "sending"].includes(role.status),
  ).length;
  const selectedState = selected
    ? roleStatusDisplay(selected.status, Boolean(selected.error))
    : null;

  function show(role: string) {
    const url = roleUrl(window.location.href, role);
    window.history.pushState({}, "", url);
    setSelectedId(role);
    setMobileNavOpen(false);
  }

  return (
    <div className="app-shell">
      <a className="skip-workspace" href="#workspace">
        跳到工作区
      </a>
      <aside
        className={`sidebar ${mobileNavOpen ? "is-drawer-open" : ""}`}
        aria-label="协议角色"
      >
        <div className="brand">
          <span className="brand-mark" aria-hidden="true">PTL</span>
          <div className="brand-text">
            <strong>Protocol Target Lab</strong>
            <span className="brand-sub">
              {protocols.length > 0
                ? `${protocolCount} 类协议 · ${protocols.length} 个角色`
                : "WORKBENCH"}
            </span>
          </div>
        </div>
        <button
          ref={mobileToggleRef}
          type="button"
          className="mobile-nav-toggle"
          aria-expanded={mobileNavOpen}
          aria-controls="protocol-nav-drawer"
          onClick={() => setMobileNavOpen((open) => !open)}
        >
          <span className="mobile-nav-current">
            {selectedState && (
              <span
                className={`status-dot is-${selectedState.tone}`}
                aria-hidden="true"
              />
            )}
            <span className="mobile-nav-title">
              {selected?.name ?? "选择协议角色"}
            </span>
          </span>
          <span className="mobile-nav-meta">
            {activeCount > 0 && (
              <span className="sidebar-count active">{activeCount} 运行中</span>
            )}
            <span className="mobile-nav-indicator" aria-hidden="true">
              {mobileNavOpen ? "收起 ▴" : "切换 ▾"}
            </span>
          </span>
        </button>
        <div className="sidebar-section">
          <span>协议角色</span>
          <span className="sidebar-counts">
            {isFiltering && (
              <span className="sidebar-count">
                {visibleNavigation.length}/{allNavigation.length}
              </span>
            )}
            {activeCount > 0 ? (
              <span className="sidebar-count active">{activeCount} 运行中</span>
            ) : !isFiltering ? (
              <span className="sidebar-count">{allNavigation.length}</span>
            ) : null}
          </span>
        </div>
        <div
          id="protocol-nav-drawer"
          className={`sidebar-drawer ${mobileNavOpen ? "is-open" : ""}`}
        >
          <div className="sidebar-search">
            <input
              ref={searchInputRef}
              type="search"
              className="sidebar-search-input"
              aria-label="筛选协议角色"
              placeholder="筛选协议、角色或实现方案…"
              value={navQuery}
              onChange={(event) => setNavQuery(event.target.value)}
            />
            {navQuery && (
              <button
                type="button"
                className="sidebar-search-clear"
                aria-label="清空筛选"
                onClick={() => {
                  setNavQuery("");
                  searchInputRef.current?.focus();
                }}
              >
                ×
              </button>
            )}
          </div>
          <nav className="protocol-navigation" aria-label="已发布角色">
            {visibleNavigation.length > 0 ? (
              visibleNavigation.map((role) => {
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
              })
            ) : isFiltering ? (
              <p className="sidebar-empty">未找到匹配角色</p>
            ) : null}
          </nav>
        </div>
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
                  {selected.protocol.toUpperCase()} · {roleKindLabel(selected.role)}
                </span>
                <h1>{selected.name}</h1>
                {selected.implementation && (
                  <p className="role-implementation">
                    实现方案：{selected.implementation}
                  </p>
                )}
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
            {allNavigation.map((descriptor) => {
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
