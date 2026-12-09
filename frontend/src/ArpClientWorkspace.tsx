import { useEffect, useRef, useState } from "react";
import { guideText } from "./protocol-description";
import {
  arpClientAllowedScenarios, arpClientModeLabels, arpClientModes, arpClientScenarioLabels,
  type ArpClientMode, type ArpClientScenario,
} from "./arp-client-config";
import {
  arpEndpoint, arpRequestDefaults, isActiveArpRun, legacyArpPending, prepareArpSingle, switchArpMode, validateArpRequest,
  type ArpRequestForm, type ArpRun, type ArpWorkspace, type ModeDrafts,
} from "./arp-client-workspace";
import { requestApi, requestId, submitClientRequest } from "./http-client";

const statuses: Record<ArpRun["status"], string> = {
  running: "执行中", stopping: "停止中", completed: "已完成", stopped: "已停止", failed: "执行失败",
};

export default function ArpClientWorkspace({ visible, onFormChange }: {
  visible: boolean;
  onFormChange: (form: ArpRequestForm | null) => void;
}) {
  const [form, setForm] = useState<ArpRequestForm>(arpRequestDefaults);
  const [state, setState] = useState<ArpWorkspace | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [syncError, setSyncError] = useState("");
  const fields = useRef<HTMLDivElement>(null);
  const drafts = useRef<ModeDrafts>({});
  const edited = useRef(false);
  const mounted = useRef(false);
  const lastState = useRef<ArpWorkspace | null>(null);
  const generation = useRef(0);
  const polling = useRef(false);

  async function refresh(force = false) {
    if (polling.current && !force) return;
    const request = ++generation.current;
    polling.current = true;
    try {
      const next = await requestApi<ArpWorkspace>(arpEndpoint);
      if (!mounted.current || request !== generation.current) return;
      const previous = lastState.current;
      if (previous && previous.session_id !== next.session_id && isActiveArpRun(previous.current))
        setNotice("管理端会话已改变。上一轮结果不可用。");
      lastState.current = next;
      if (!edited.current && next.last_form) setForm(next.last_form);
      setState(next);
      setSyncError("");
    } catch (cause) {
      if (mounted.current && request === generation.current) setSyncError((cause as Error).message);
    } finally {
      if (request === generation.current) polling.current = false;
    }
  }

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; generation.current++; polling.current = false; };
  }, []);

  useEffect(() => {
    if (!visible) return;
    void refresh(true);
    const timer = window.setInterval(() => void refresh(), 600);
    const focus = () => void refresh(true);
    window.addEventListener("focus", focus);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", focus);
    };
  }, [visible]);

  useEffect(() => {
    onFormChange(state ? form : null);
  }, [form, Boolean(state), onFormChange]);

  function edit(patch: Partial<ArpRequestForm>) {
    edited.current = true;
    setForm(value => ({ ...value, ...patch }));
  }

  const run = state?.current;
  const active = isActiveArpRun(run);
  const legacy = state?.legacy;
  const handoff = legacyArpPending(legacy);
  const disabled = !state || busy || active || state.busy || handoff || Boolean(syncError || state.environment_error);

  async function act(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (cause) {
      if (mounted.current) setError((cause as Error).message);
    } finally {
      if (mounted.current) {
        await refresh(true);
        if (mounted.current) setBusy(false);
      }
    }
  }

  function send(repeat: boolean) {
    if (disabled || !state) return;
    const outgoing = repeat ? form : prepareArpSingle(form, state.last_form ?? arpRequestDefaults, state.limits);
    const problem = validateArpRequest(outgoing, state.limits);
    if (problem) {
      setError(problem.message);
      const target = fields.current?.querySelector<HTMLElement>(`#arp-request-${problem.field}`);
      target?.focus({ preventScroll: true });
      target?.scrollIntoView({ block: "nearest", inline: "nearest" });
      return;
    }
    void act(async () => {
      const receipt = await submitClientRequest(arpEndpoint, {
        session_id: state.session_id, request_id: requestId(), repeat, form: outgoing,
      });
      if (receipt.durability_unconfirmed) setNotice("请求已受理，参数保存耐久性未确认。");
      if (receipt.run_available === false) setNotice(`请求已受理，运行 ${receipt.run_id} 的详情已被替换。`);
    });
  }

  function address(field: "source_mac" | "source_ip" | "server_mac" | "server_ip" | "assigned_ip", label: string) {
    return <label>{label}<input id={`arp-request-${field}`} spellCheck={false} autoComplete="off"
      value={form[field] ?? ""} onChange={event => edit({ [field]: event.target.value })} /></label>;
  }

  function numeric(field: "timeout_ms" | "count" | "interval_ms", label: string, min: number, max: number) {
    return <label>{label}<input id={`arp-request-${field}`} type="number" min={min} max={max}
      value={Number.isNaN(form[field]) ? "" : form[field]} onChange={event => edit({ [field]: event.target.valueAsNumber })} /></label>;
  }

  return <div className="arp-client-workspace" ref={fields}>
    <section className="panel arp-request-panel" aria-labelledby="workspace-operations">
      <div className="arp-operation">
        <h2 id="workspace-operations" tabIndex={-1}>请求</h2>
        <label>选择操作<select value={form.mode} onChange={event => {
          edited.current = true;
          setForm(switchArpMode(form, event.target.value as ArpClientMode, drafts.current));
          setError("");
        }}>
          {arpClientModes.map(mode => <option key={mode} value={mode}>{arpClientModeLabels[mode]}</option>)}
        </select></label>
      </div>
      <div className="arp-request-fields" role="region" aria-label="请求参数" tabIndex={0}>
        <div className="arp-form-grid">
          <label>链路<select value={form.link.mode} onChange={event =>
            edit({ link: event.target.value === "host-interface"
              ? { mode: "host-interface", interface: "" } : { mode: "docker-bridge" } })}>
            <option value="docker-bridge">隔离 Docker Bridge</option>
            <option value="host-interface">宿主机以太网接口</option>
          </select></label>
          {form.link.mode === "host-interface" && <label>接口名称<input id="arp-request-interface" maxLength={15}
            value={form.link.interface} onChange={event => edit({ link: { mode: "host-interface", interface: event.target.value } })} /></label>}
          {address("source_mac", form.mode === "rarp" ? "源 MAC（查询对象）" : "源 MAC")}
          {form.mode !== "rarp" && address("source_ip", "源 IP")}
          {address("server_ip", form.mode === "whois" || form.mode === "response-fuzz" ? "目标 IP" : "预期对端 IP")}
          {address("server_mac", form.mode === "inarp" ? "已知对端 MAC" : "预期对端 MAC")}
          {form.mode === "rarp" && address("assigned_ip", "预期分配 IP")}
          <label>请求场景<select id="arp-request-scenario" value={form.request_scenario.mode}
            onChange={event => edit({ request_scenario: { mode: event.target.value as ArpClientScenario } })}>
            {arpClientAllowedScenarios[form.mode].map(scenario => <option value={scenario} key={scenario}>{arpClientScenarioLabels[scenario]}</option>)}
          </select></label>
          {numeric("timeout_ms", "应答超时（毫秒）", state?.limits.min_timeout_ms ?? 10, state?.limits.max_timeout_ms ?? 60000)}
        </div>
      </div>
      <div className="arp-send-area">
        <div className="arp-form-grid">
          {numeric("count", "重复发送次数", 1, state?.limits.max_count ?? 100)}
          {numeric("interval_ms", "发送间隔（毫秒）", 0, state?.limits.max_interval_ms ?? 60000)}
        </div>
        <div className="http-client-actions">
          <button type="button" className="button primary" disabled={disabled} onClick={() => send(false)}>发送一次</button>
          <button type="button" className="button" disabled={disabled} onClick={() => send(true)}>重复发送</button>
          {active && run && <button type="button" className="button" disabled={busy || run.status === "stopping"}
            onClick={() => void act(async () => { await requestApi(`${arpEndpoint}/runs/${run.run_id}/stop`, "POST"); })}>停止请求</button>}
        </div>
        {error && <p className="action-feedback error" role="alert">{error}</p>}
        {syncError && <p className="action-feedback error" role="alert">{syncError}</p>}
        {state?.environment_error && <p className="action-feedback error" role="alert">{state.environment_error}</p>}
        {notice && <p className="action-feedback" role="status">{notice}</p>}
        {state?.storage_error && <p className="muted" role="status">上次请求参数无法读取。</p>}
        {handoff && legacy && <div className="arp-handoff">
          <span>旧 ARP 实例待交接。{legacy.error || legacy.runtime_error}</span>
          <button type="button" className="button" disabled={busy || Boolean(legacy.operation)}
            onClick={() => void act(async () => { await requestApi(`/api/instances/${encodeURIComponent(legacy.id)}/stop`, "POST"); })}>停止旧实例</button>
        </div>}
      </div>
    </section>
    <section className="panel arp-details" aria-label="请求结构">
      <h2>请求结构</h2>
      <p>{guideText("arp-client.configuration.arpclientconfigform.025")}</p>
      <p>{guideText("arp-client.configuration.arpclientconfigform.026")}</p>
    </section>
    <section className="panel arp-details" aria-labelledby="arp-client-result">
      <h2 id="arp-client-result">请求结果</h2>
      {run ? <>
        <p role="status">{statuses[run.status]} · 已开始 {run.started}/{run.count} · 已确认发送 {run.sent}{run.in_flight && " · 当前轮等待应答"}</p>
        <p className="muted">运行 ID <code>{run.run_id}</code></p>
        {run.error && <p className="action-feedback error" role="alert">{run.error}</p>}
        <ol className="http-attempt-list">
          {run.attempts.map(attempt => <li key={attempt.round}>
            {attempt.mapping ? `${attempt.mapping.mapping_ip} → ${attempt.mapping.mapping_mac}`
              : attempt.status === "timeout" ? (attempt.negative_silent ? "超时（预期静默）" : "超时")
              : attempt.sent === null ? "发帧结果未知" : "发送或结果读取失败"}
            {attempt.elapsed_ms !== null && ` · ${attempt.elapsed_ms} ms`}
            {Boolean(attempt.unexpected_responses) && ` · 非预期应答 ${attempt.unexpected_responses}`}
            {attempt.error && ` · ${attempt.error}`}
          </li>)}
        </ol>
        {run.attempts.length > 0 && <p className="muted">结果归于当前等待窗口。同样的迟到应答可能无法区分。</p>}
      </> : <p className="muted">发送请求后查看结果。</p>}
    </section>
  </div>;
}
