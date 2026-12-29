import { useEffect, useRef, useState } from "react";
import { invokeRole, submitRole } from "../../../framework/role-api";
import { useAutoScroll } from "../../../shared/useAutoScroll";
import {
  formatAttemptLine,
  formatMetricMs,
  initialFormFor,
  prepareOutgoingForm,
  validateForm,
  type NtpClientSpec,
  type RequestForm,
  type Run,
  type Workspace,
} from "./ntp-client.ts";

const statuses: Record<Run["status"], string> = {
  running: "执行中",
  stopping: "停止中",
  completed: "已完成",
  stopped: "已停止",
};

export default function NtpClientWorkspace({
  spec,
  role_id,
  onRunChange,
  unavailable,
}: {
  spec: NtpClientSpec;
  role_id: string;
  unavailable: boolean;
  onRunChange: () => void;
}) {
  const [form, setForm] = useState<RequestForm>(() => initialFormFor(spec));
  const [state, setState] = useState<Workspace | null>(null);
  const [busy, setBusy] = useState(false);
  const submitting = useRef(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [syncError, setSyncError] = useState("");
  const revision = useRef(0);
  const edited = useRef(false);
  const lastSession = useRef<string | null>(null);
  const seenRun = useRef<Run | null>(null);
  const generation = useRef(0);
  const mounted = useRef(false);
  const polling = useRef(false);

  async function refresh(force = false) {
    if (polling.current && !force) return;
    polling.current = true;
    const request = ++generation.current;
    try {
      const next = await invokeRole<Workspace>(role_id, "status");
      if (!mounted.current || request !== generation.current) return;
      if (next.role_id !== role_id) {
        throw new Error("请求状态与当前角色不一致。");
      }
      if (
        lastSession.current &&
        next.session_id !== lastSession.current &&
        ["running", "stopping"].includes(seenRun.current?.status ?? "")
      ) {
        setNotice("管理端会话已改变，原任务结果不再可用。");
      }
      lastSession.current = next.session_id;
      const statusChanged = seenRun.current?.status !== next.current?.status;
      seenRun.current = next.current;
      if (!edited.current) setForm(next.last_form ?? initialFormFor(spec));
      setState(next);
      setSyncError("");
      if (statusChanged) onRunChange();
    } catch (cause) {
      if (mounted.current && request === generation.current) {
        setSyncError((cause as Error).message);
      }
    } finally {
      if (request === generation.current) polling.current = false;
    }
  }

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      generation.current++;
      polling.current = false;
    };
  }, []);

  useEffect(() => {
    void refresh(true);
    const timer = window.setInterval(() => void refresh(), 1000);
    const focus = () => void refresh(true);
    window.addEventListener("focus", focus);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", focus);
    };
  }, [role_id]);

  const run = state?.current;
  const active = run?.status === "running" || run?.status === "stopping";
  const limits = state?.limits;
  const attemptCount = run?.attempts.length ?? 0;
  const lastAttemptNumber =
    attemptCount > 0 ? (run?.attempts[attemptCount - 1]?.number ?? 0) : 0;
  const attemptsKey = `${run?.status ?? ""}:${run?.started ?? 0}:${attemptCount}:${lastAttemptNumber}`;
  const {
    containerRef: attemptsRef,
    following: followingAttempts,
    hasNew: hasNewAttempts,
    onScroll: onAttemptsScroll,
    followBottom: followAttemptsBottom,
  } = useAutoScroll<HTMLOListElement>(attemptsKey);
  const previousAttemptCount = useRef(0);
  useEffect(() => {
    if (attemptCount < previousAttemptCount.current) {
      followAttemptsBottom();
    }
    previousAttemptCount.current = attemptCount;
  }, [attemptCount, followAttemptsBottom]);

  function edit(patch: Partial<RequestForm>) {
    edited.current = true;
    revision.current++;
    setForm((current) => ({ ...current, ...patch }));
  }

  async function send(repeat: boolean) {
    if (submitting.current || unavailable || busy || active || !state) return;
    const outgoing = prepareOutgoingForm(form, repeat);
    const inputError = validateForm(outgoing, spec, state.limits);
    if (inputError) {
      setError(inputError);
      return;
    }
    const sentRevision = revision.current;
    submitting.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const result = await submitRole<{ durability_unconfirmed: boolean }>(
        role_id,
        "send",
        outgoing,
      );
      if (sentRevision === revision.current) {
        edited.current = false;
        setForm(outgoing);
      }
      setNotice(
        result.durability_unconfirmed
          ? "请求已受理，参数保存耐久性未确认。"
          : "请求已受理。",
      );
      followAttemptsBottom();
      if (mounted.current) await refresh(true);
    } catch (cause) {
      if (mounted.current) setError((cause as Error).message);
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }

  async function stop() {
    if (submitting.current || !run || run.status !== "running" || busy) return;
    submitting.current = true;
    setBusy(true);
    setError("");
    try {
      await invokeRole(role_id, "stop");
      if (mounted.current) await refresh(true);
    } catch (cause) {
      if (mounted.current) setError((cause as Error).message);
    } finally {
      submitting.current = false;
      setBusy(false);
    }
  }

  const versions = limits?.versions ?? [...spec.allowedVersions];
  const lastOk = run?.last && run.last.responded ? run.last : null;

  return (
    <div className="ntp-client-workspace">
      <section
        className="panel"
        aria-labelledby={`ntp-client-req-${spec.profile}`}
      >
        <div className="panel-heading">
          <h2 id={`ntp-client-req-${spec.profile}`}>{spec.requestHeading}</h2>
        </div>
        <p className="muted">{spec.subtitle}</p>
        {syncError && (
          <p className="banner error" role="alert">
            无法同步 {spec.displayName} 状态：{syncError}
          </p>
        )}
        {state?.storage_error && (
          <p className="muted" role="status">
            上次参数无法读取，可以填写新请求。
          </p>
        )}
        <form
          className="ntp-client-form"
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            void send(false);
          }}
        >
          <div className="ntp-client-grid">
            <label>
              目标主机
              <input
                value={form.host}
                onChange={(e) => edit({ host: e.target.value })}
                placeholder="127.0.0.1"
                spellCheck={false}
              />
            </label>
            <label>
              目标 UDP 端口（1–65535）
              <input
                type="number"
                min={1}
                max={65535}
                value={Number.isNaN(form.port) ? "" : form.port}
                onChange={(e) => edit({ port: e.target.valueAsNumber })}
              />
            </label>
            <label>
              协议版本
              <select
                value={form.version}
                onChange={(e) => edit({ version: Number(e.target.value) })}
              >
                {versions.map((ver) => (
                  <option key={ver} value={ver}>
                    {spec.profile.toUpperCase()} v{ver}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <hr className="ntp-client-divider" />
          <div className="ntp-client-grid">
            <label>
              超时（{limits?.min_timeout_ms ?? 200}–
              {limits?.max_timeout_ms ?? 15000} ms）
              <input
                type="number"
                min={limits?.min_timeout_ms ?? 200}
                max={limits?.max_timeout_ms ?? 15000}
                value={Number.isNaN(form.timeout_ms) ? "" : form.timeout_ms}
                onChange={(e) => edit({ timeout_ms: e.target.valueAsNumber })}
              />
            </label>
            <label>
              发送次数（{limits?.min_count ?? 1}–{limits?.max_count ?? 100}）
              <input
                type="number"
                min={limits?.min_count ?? 1}
                max={limits?.max_count ?? 100}
                value={Number.isNaN(form.count) ? "" : form.count}
                onChange={(e) => edit({ count: e.target.valueAsNumber })}
              />
            </label>
            <label>
              发送间隔（{limits?.min_interval_ms ?? 0}–
              {limits?.max_interval_ms ?? 5000} ms）
              <input
                type="number"
                min={limits?.min_interval_ms ?? 0}
                max={limits?.max_interval_ms ?? 5000}
                value={Number.isNaN(form.interval_ms) ? "" : form.interval_ms}
                onChange={(e) => edit({ interval_ms: e.target.valueAsNumber })}
              />
            </label>
          </div>
          {error && (
            <p className="action-feedback error" role="alert">
              {error}
            </p>
          )}
          {notice && (
            <p className="action-feedback" role="status">
              {notice}
            </p>
          )}
          <div className="ntp-client-actions">
            <button
              type="submit"
              className="button primary"
              disabled={unavailable || !state || busy || active}
            >
              发送一次
            </button>
            <button
              type="button"
              className="button"
              disabled={unavailable || !state || busy || active}
              onClick={() => void send(true)}
            >
              重复发送
            </button>
            {active && (
              <button
                type="button"
                className="button"
                disabled={busy || run.status === "stopping"}
                onClick={() => void stop()}
              >
                停止请求
              </button>
            )}
          </div>
        </form>
      </section>

      <section
        className="panel"
        aria-labelledby={`ntp-client-res-${spec.profile}`}
      >
        <div className="panel-heading">
          <h2 id={`ntp-client-res-${spec.profile}`}>查询结果</h2>
          {run && run.attempts.length > 0 && (
            <div className="ntp-result-tools">
              {!followingAttempts ? (
                <button
                  type="button"
                  className={`button ntp-follow-button ${hasNewAttempts ? "highlight" : ""}`}
                  onClick={followAttemptsBottom}
                >
                  {hasNewAttempts ? "有新记录 · 跳到最新 ↓" : "跳到最新 ↓"}
                </button>
              ) : (
                active && (
                  <span className="ntp-follow-status">自动跟随最新</span>
                )
              )}
            </div>
          )}
        </div>
        {run ? (
          <>
            <p role="status">
              {statuses[run.status]} · 已开始 {run.started}/{run.count} · 已完成{" "}
              {run.attempts.length} · 收到响应 {run.received} · 执行错误{" "}
              {run.failed}
              {run.in_flight && " · 等待响应"}
            </p>
            {run.durability_unconfirmed && (
              <p className="muted">参数保存耐久性未确认。</p>
            )}
            {lastOk && (
              <dl className="ntp-metric-grid">
                <div>
                  <dt>Stratum / Leap</dt>
                  <dd>
                    {lastOk.stratum} / {lastOk.leap}
                  </dd>
                </div>
                <div>
                  <dt>Mode / Version</dt>
                  <dd>
                    {lastOk.mode} / v{lastOk.version}
                  </dd>
                </div>
                <div>
                  <dt>Ref ID</dt>
                  <dd>{lastOk.ref_id ?? "—"}</dd>
                </div>
                <div>
                  <dt>Offset</dt>
                  <dd>{formatMetricMs(lastOk.offset_ms)}</dd>
                </div>
                <div>
                  <dt>Delay</dt>
                  <dd>{formatMetricMs(lastOk.delay_ms)}</dd>
                </div>
                <div>
                  <dt>Root Delay / Disp</dt>
                  <dd>
                    {formatMetricMs(lastOk.root_delay_ms)} /{" "}
                    {formatMetricMs(lastOk.root_dispersion_ms)}
                  </dd>
                </div>
                <div className="ntp-metric-wide">
                  <dt>Transmit Timestamp (UTC)</dt>
                  <dd>{lastOk.tx_timestamp ?? "—"}</dd>
                </div>
              </dl>
            )}
            {run.attempts.length > 0 && (
              <ol
                ref={attemptsRef}
                className="ntp-attempt-list"
                onScroll={onAttemptsScroll}
              >
                {run.attempts.map((attempt) => (
                  <li
                    key={attempt.number}
                    className={
                      attempt.error ? "ntp-attempt-error" : "ntp-attempt-ok"
                    }
                  >
                    {formatAttemptLine(attempt)}
                  </li>
                ))}
              </ol>
            )}
            {run.last && (
              <div className="ntp-response-preview">
                <h3>最近一次响应</h3>
                <pre>{JSON.stringify(run.last, null, 2)}</pre>
              </div>
            )}
          </>
        ) : (
          <p className="muted">
            {state ? "发送查询后查看时间同步指标。" : "正在读取请求状态…"}
          </p>
        )}
      </section>
    </div>
  );
}
