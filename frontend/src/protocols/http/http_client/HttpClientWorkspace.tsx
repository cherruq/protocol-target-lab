import { useEffect, useRef, useState } from "react";
import { invokeRole, submitRole } from "../../../framework/role-api";
import { useAutoScroll } from "../../../shared/useAutoScroll";
import {
  clearCredentials,
  initialForm,
  roleRequest,
  validateForm,
  type RequestForm,
  type Run,
  type Workspace,
} from "./http_client";

const statuses: Record<Run["status"], string> = {
  running: "执行中",
  stopping: "停止中",
  completed: "已完成",
  stopped: "已停止",
};

export default function HttpClientWorkspace({
  role_id,
  onRunChange,
  unavailable,
}: {
  role_id: string;
  unavailable: boolean;
  onRunChange: () => void;
}) {
  const [form, setForm] = useState<RequestForm>(initialForm);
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
      if (next.role_id !== role_id) throw new Error("请求状态与当前角色不一致。");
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
      if (!edited.current) setForm(next.last_form ?? initialForm);
      setState(next);
      setSyncError("");
      if (statusChanged) onRunChange();
    } catch (cause) {
      if (mounted.current && request === generation.current)
        setSyncError((cause as Error).message);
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
    attemptCount > 0 ? run?.attempts[attemptCount - 1]?.number ?? 0 : 0;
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
    const outgoing = repeat ? form : { ...form, count: 1 };
    const inputError = validateForm(outgoing, state.limits);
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
        roleRequest(outgoing),
      );
      if (sentRevision === revision.current) {
        edited.current = false;
        setForm(clearCredentials(outgoing));
      } else {
        // Keep new draft fields, but retire unchanged one-use header values.
        setForm((current) => ({
          ...current,
          headers: clearCredentials(current).headers.map((cleared, i) =>
            outgoing.headers.includes(current.headers[i])
              ? cleared
              : current.headers[i],
          ),
        }));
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

  return (
    <div className="http-client-workspace">
      <section className="panel" aria-labelledby="http-client-request">
        <div className="panel-heading">
          <h2 id="http-client-request">请求</h2>
        </div>
        <p className="muted">请求由部署在管理机上的独立执行容器发出。</p>
        {syncError && (
          <p className="banner error" role="alert">
            无法同步 HTTP Client 状态：{syncError}
          </p>
        )}
        {state?.storage_error && (
          <p className="muted" role="status">
            上次参数无法读取，可以填写新请求。
          </p>
        )}
        <div className="http-request-address">
          <label>
            方法
            <select
              value={form.method}
              onChange={(e) => edit({ method: e.target.value })}
            >
              {(limits?.methods ?? ["GET"]).map((method) => (
                <option key={method}>{method}</option>
              ))}
            </select>
          </label>
          <label>
            目标 URL
            <input
              value={form.url}
              onChange={(e) => edit({ url: e.target.value })}
              placeholder="https://example.test/path"
              spellCheck={false}
            />
          </label>
        </div>
        <fieldset className="http-request-headers">
          <legend>请求头</legend>
          {form.headers.map((header, index) => (
            <div className="http-header-row" key={index}>
              <input
                aria-label={`请求头名称 ${index + 1}`}
                placeholder="Content-Type"
                value={header.name}
                onChange={(e) =>
                  edit({
                    headers: form.headers.map((item, i) =>
                      index === i ? { ...item, name: e.target.value } : item,
                    ),
                  })
                }
              />
              <input
                aria-label={`请求头值 ${index + 1}`}
                value={header.value}
                autoComplete="off"
                onChange={(e) =>
                  edit({
                    headers: form.headers.map((item, i) =>
                      index === i ? { ...item, value: e.target.value } : item,
                    ),
                  })
                }
              />
              <button
                type="button"
                className="button"
                aria-label={`移除请求头 ${index + 1}`}
                onClick={() =>
                  edit({ headers: form.headers.filter((_, i) => i !== index) })
                }
              >
                移除
              </button>
            </div>
          ))}
          <button
            type="button"
            className="button"
            disabled={!limits || form.headers.length >= limits.header_count}
            onClick={() =>
              edit({ headers: [...form.headers, { name: "", value: "" }] })
            }
          >
            添加请求头
          </button>
        </fieldset>
        <label>
          请求正文
          <textarea
            rows={4}
            value={form.body}
            onChange={(e) => edit({ body: e.target.value })}
            spellCheck={false}
          />
        </label>
        <label>
          应答超时（毫秒）
          <input
            type="number"
            min={1}
            max={limits?.max_timeout_ms}
            value={Number.isNaN(form.timeout_ms) ? "" : form.timeout_ms}
            onChange={(e) => edit({ timeout_ms: e.target.valueAsNumber })}
          />
        </label>
        <hr className="http-request-divider" />
        <div className="http-request-options">
          <label>
            次数（1–{limits?.max_count ?? 100}）
            <input
              type="number"
              min={1}
              max={limits?.max_count}
              value={Number.isNaN(form.count) ? "" : form.count}
              onChange={(e) => edit({ count: e.target.valueAsNumber })}
            />
          </label>
          <label>
            间隔（毫秒）
            <input
              type="number"
              min={0}
              max={limits?.max_interval_ms}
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
        <div className="http-client-actions">
          <button
            type="button"
            className="button primary"
            disabled={unavailable || !state || busy || active}
            onClick={() => void send(false)}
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
      </section>
      <section className="panel" aria-labelledby="http-client-result">
        <div className="panel-heading">
          <h2 id="http-client-result">请求结果</h2>
          {run && run.attempts.length > 0 && (
            <div className="http-result-tools">
              {!followingAttempts ? (
                <button
                  type="button"
                  className={`button http-follow-button ${hasNewAttempts ? "highlight" : ""}`}
                  onClick={followAttemptsBottom}
                >
                  {hasNewAttempts ? "有新记录 · 跳到最新 ↓" : "跳到最新 ↓"}
                </button>
              ) : (
                active && (
                  <span className="http-follow-status">自动跟随最新</span>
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
            {run.attempts.length > 0 && (
              <ol
                ref={attemptsRef}
                className="http-attempt-list"
                onScroll={onAttemptsScroll}
              >
                {run.attempts.map((attempt) => {
                  const tone = attempt.error
                    ? "http-attempt-error"
                    : attempt.status_code != null && attempt.status_code >= 500
                      ? "http-attempt-error"
                      : attempt.status_code != null &&
                          attempt.status_code >= 400
                        ? "http-attempt-warn"
                        : "http-attempt-ok";
                  return (
                    <li key={attempt.number} className={tone}>
                      {attempt.status_code != null
                        ? `HTTP ${attempt.status_code}`
                        : "未收到 HTTP 响应"}
                      {" · "}
                      {attempt.elapsed_ms} ms
                      {attempt.error && ` · ${attempt.error.message}`}
                    </li>
                  );
                })}
              </ol>
            )}
            {run.last && (
              <div className="http-response-preview">
                <h3>最近一次响应</h3>
                {(run.last.headers.length > 0 ||
                  run.last.headers_truncated) && (
                  <details>
                    <summary>
                      响应头{run.last.headers_truncated && "（已截断）"}
                    </summary>
                    <pre>
                      {run.last.headers
                        .map((header) => `${header.name}: ${header.value}`)
                        .join("\n")}
                    </pre>
                  </details>
                )}
                {run.last.body_truncated && (
                  <p className="muted">正文预览已截断。</p>
                )}
                {run.last.body_encoding === "hex" && (
                  <p className="muted">十六进制预览</p>
                )}
                {run.last.body && <pre>{run.last.body}</pre>}
              </div>
            )}
          </>
        ) : (
          <p className="muted">
            {state ? "发送请求后查看结果。" : "正在读取请求状态…"}
          </p>
        )}
      </section>
    </div>
  );
}
