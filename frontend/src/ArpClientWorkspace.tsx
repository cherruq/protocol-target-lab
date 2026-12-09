import { useEffect, useRef, useState } from "react";
import { guideText } from "./protocol-description";
import {
  arpClientAllowedScenarios, arpClientModeLabels, arpClientModes, arpClientScenarioLabels,
  type ArpClientMode, type ArpClientScenario,
} from "./arp-client-config";
import {
  arpEndpoint, arpInterfaceSource, arpRequestDefaults, arpRequestPayload,
  isActiveArpRun, isNormalWhois, legacyArpPending, prepareArpSingle, switchArpMode, validateArpRequest,
  type ArpInterface, type ArpRequestForm, type ArpRun, type ArpWorkspace, type ModeDrafts,
} from "./arp-client-workspace";
import { requestApi, requestId, submitClientRequest } from "./http-client";

const statuses: Record<ArpRun["status"], string> = {
  running: "执行中", stopping: "停止中", completed: "已完成", stopped: "已停止", failed: "执行失败",
};

export default function ArpClientWorkspace({ visible }: { visible: boolean }) {
  const [form, setForm] = useState<ArpRequestForm>(arpRequestDefaults);
  const [state, setState] = useState<ArpWorkspace | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [problem, setProblem] = useState<ReturnType<typeof validateArpRequest>>(null);
  const [notice, setNotice] = useState("");
  const [syncError, setSyncError] = useState("");
  const [interfaces, setInterfaces] = useState<ArpInterface[] | null>(null);
  const [interfaceError, setInterfaceError] = useState(false);
  const [interfaceRevision, setInterfaceRevision] = useState(0);
  const fields = useRef<HTMLDivElement>(null);
  const bridgeSource = useRef<Pick<ArpRequestForm, "source_mac" | "source_ip">>(arpRequestDefaults);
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

  const host = form.link.mode === "host-interface";
  const interfaceName = form.link.mode === "host-interface" ? form.link.interface : "";
  const selectedInterface = interfaces?.find(iface => iface.name === interfaceName);
  const interfaceProblem = host && interfaces && interfaceName && !selectedInterface?.up
    ? selectedInterface ? "所选接口已停用，请选择其他接口。" : "上次所选接口已不可用，请重新选择。"
    : "";

  useEffect(() => {
    if (!visible || !host) return;
    let current = true;
    setInterfaces(null);
    setInterfaceError(false);
    requestApi<ArpInterface[]>(arpEndpoint + "/interfaces").then(
      rows => { if (current) setInterfaces(rows); },
      () => { if (current) setInterfaceError(true); },
    );
    return () => { current = false; };
  }, [visible, host, interfaceRevision, state?.session_id]);

  useEffect(() => {
    if (!problem) return;
    const target = fields.current?.querySelector<HTMLElement>(`#arp-request-${problem.field}`);
    target?.focus({ preventScroll: true });
    target?.closest(".arp-field, .arp-interface-picker")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [problem]);

  function edit(patch: Partial<ArpRequestForm>) {
    edited.current = true;
    setProblem(null);
    setForm(value => ({ ...value, ...patch }));
  }

  const run = state?.current;
  const active = isActiveArpRun(run);
  const legacy = state?.legacy;
  const handoff = legacyArpPending(legacy);
  const disabled = !state || busy || active || state.busy || handoff
    || Boolean(syncError || state.environment_error) || (host && !interfaces);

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
    const request = arpRequestPayload(form);
    const outgoing = repeat ? request : prepareArpSingle(request, state.last_form ?? arpRequestDefaults, state.limits);
    const problem = interfaceProblem ? { field: "interface", message: interfaceProblem }
      : validateArpRequest(outgoing, state.limits)
        ?? (selectedInterface && outgoing.source_mac.toLowerCase() !== selectedInterface.mac
          ? { field: "source_mac", message: "源 MAC 须与所选接口的实际 MAC 一致。" } : null);
    setProblem(problem);
    if (problem) {
      setError("");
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

  function validationProps(field: string) {
    return problem?.field === field
      ? { "aria-invalid": true, "aria-describedby": `arp-request-${field}-error` }
      : {};
  }

  function validationMessage(field: string) {
    return problem?.field === field &&
      <span id={`arp-request-${field}-error`} className="arp-field-error" role="alert">{problem.message}</span>;
  }

  function address(field: "source_mac" | "source_ip" | "server_mac" | "server_ip" | "assigned_ip", label: string, list?: string) {
    return <div className="arp-field">
      <label>{label}<input id={`arp-request-${field}`} spellCheck={false} autoComplete="off" list={list}
        {...validationProps(field)} value={form[field] ?? ""} onChange={event => edit({ [field]: event.target.value })} /></label>
      {validationMessage(field)}
    </div>;
  }

  function numeric(field: "timeout_ms" | "count" | "interval_ms", label: string, min: number, max: number) {
    return <div className="arp-field">
      <label>{label}<input id={`arp-request-${field}`} type="number" min={min} max={max}
        {...validationProps(field)} value={Number.isNaN(form[field]) ? "" : form[field]}
        onChange={event => edit({ [field]: event.target.valueAsNumber })} /></label>
      {validationMessage(field)}
    </div>;
  }

  return <div className="arp-client-workspace" ref={fields}>
    <section className="panel arp-request-panel" aria-labelledby="arp-client-request">
      <div className="arp-request-fields">
        <h2 id="arp-client-request">请求参数</h2>
        <fieldset className="arp-form-group">
          <legend>请求选项</legend>
          <div className="arp-form-grid arp-request-options">
            <label>选择操作<select value={form.mode} onChange={event => {
              const next = switchArpMode(form, event.target.value as ArpClientMode, drafts.current);
              edit(host && form.mode === "rarp" && next.source_ip === null
                ? { ...next, source_ip: arpInterfaceSource(selectedInterface).source_ip } : next);
              setError("");
            }}>
              {arpClientModes.map(mode => <option key={mode} value={mode}>{arpClientModeLabels[mode]}</option>)}
            </select></label>
            <div className="arp-field">
              <label>请求场景<select id="arp-request-scenario" value={form.request_scenario.mode} {...validationProps("scenario")}
                onChange={event => edit({ request_scenario: { mode: event.target.value as ArpClientScenario } })}>
                {arpClientAllowedScenarios[form.mode].map(scenario => <option value={scenario} key={scenario}>{arpClientScenarioLabels[scenario]}</option>)}
              </select></label>
              {validationMessage("scenario")}
            </div>
            {numeric("timeout_ms", "应答超时（毫秒）", state?.limits.min_timeout_ms ?? 10, state?.limits.max_timeout_ms ?? 60000)}
          </div>
        </fieldset>
        <fieldset className="arp-form-group">
          <legend>发送接口与源地址</legend>
          <div className="arp-form-grid">
            <label>链路<select value={form.link.mode} onChange={event => {
              if (event.target.value === "host-interface") {
                bridgeSource.current = { source_mac: form.source_mac, source_ip: form.source_ip };
                setInterfaces(null);
                setInterfaceError(false);
                edit({ link: { mode: "host-interface", interface: "" }, ...arpInterfaceSource() });
              } else {
                const source = bridgeSource.current;
                edit({
                  link: { mode: "docker-bridge" },
                  source_mac: source.source_mac,
                  source_ip: form.mode === "rarp" ? null : source.source_ip ?? arpRequestDefaults.source_ip,
                });
              }
              setError("");
            }}>
              <option value="docker-bridge">隔离 Docker Bridge</option>
              <option value="host-interface">宿主机以太网接口</option>
            </select></label>
            {host && <div className="arp-interface-picker">
              <label>接口名称<select id="arp-request-interface" value={interfaceName} disabled={!interfaces}
                {...validationProps("interface")}
                onChange={event => {
                  const name = event.target.value;
                  edit({
                    link: { mode: "host-interface", interface: name },
                    ...arpInterfaceSource(interfaces?.find(iface => iface.name === name)),
                  });
                  setError("");
                }}>
                <option value="">{interfaceError ? "接口列表读取失败" : interfaces ? "请选择接口" : "正在读取接口…"}</option>
                {interfaceName && !selectedInterface && <option value={interfaceName} disabled>
                  {interfaceName}{interfaces ? "（不可用）" : ""}
                </option>}
                {interfaces?.map(iface => <option key={iface.name} value={iface.name} disabled={!iface.up}>
                  {iface.name}{iface.up ? "" : "（已停用）"}
                </option>)}
              </select></label>
              <button className="button" type="button" aria-label="刷新接口列表"
                disabled={!interfaces && !interfaceError}
                onClick={() => {
                  if (problem?.field === "interface") setProblem(null);
                  setInterfaceRevision(value => value + 1);
                }}>刷新</button>
              {validationMessage("interface")}
            </div>}
            {address("source_mac", form.mode === "rarp" ? "源 MAC（查询对象）" : "源 MAC")}
            {form.mode !== "rarp" && address("source_ip", "源 IPv4",
              selectedInterface?.ipv4.length ? "arp-source-ip-options" : undefined)}
          </div>
          {host && selectedInterface && form.mode !== "rarp" && <datalist id="arp-source-ip-options">
            {selectedInterface.ipv4.map(ip => <option key={ip} value={ip} />)}
          </datalist>}
          {host && interfaceProblem && problem?.field !== "interface" &&
            <p className="field-help" role="status">{interfaceProblem}</p>}
          {host && interfaces && !interfaces.some(iface => iface.up) &&
            <p className="field-help" role="status">当前没有已启用的以太网接口。</p>}
          {host && interfaceError && <p className="field-help" role="alert">无法读取宿主机接口，请刷新后重试。</p>}
          {selectedInterface?.up && form.mode !== "rarp" && selectedInterface.ipv4.length !== 1 &&
            <p className="field-help">{selectedInterface.ipv4.length ? "此接口有多个 IPv4 地址，请从源 IPv4 候选中选择或手动填写。"
              : "此接口没有配置 IPv4 地址，请填写本次请求使用的源 IPv4。"}</p>}
        </fieldset>
        <fieldset className="arp-form-group">
          <legend>{isNormalWhois(form) ? "查询目标" : form.mode === "rarp" ? "应答方与预期分配" : "目标与应答匹配"}</legend>
          <div className="arp-form-grid">
            {form.mode === "inarp" && address("server_mac", "已知对端 MAC")}
            {form.mode === "rarp" && address("assigned_ip", "预期分配 IP")}
            {address("server_ip", form.mode === "whois" || form.mode === "response-fuzz" ? "目标 IP" : "预期对端 IP")}
            {form.mode !== "inarp" && !isNormalWhois(form) && address("server_mac", "预期对端 MAC")}
          </div>
        </fieldset>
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
        {state?.busy && !active && !busy && !handoff &&
          <p className="muted" role="status">ARP 工作台正忙，空闲后可发送请求。</p>}
        {handoff && legacy && <div className="arp-handoff">
          <span>旧 ARP 实例待交接。{legacy.error || legacy.runtime_error}</span>
          <button type="button" className="button" disabled={busy || Boolean(legacy.operation)}
            onClick={() => void act(async () => { await requestApi(`/api/instances/${encodeURIComponent(legacy.id)}/stop`, "POST"); })}>停止旧实例</button>
        </div>}
      </div>
    </section>
    <section className="panel arp-details" aria-label="请求结构">
      <h2>请求结构</h2>
      {form.request_scenario.mode === "short-arp" && <p>{guideText("arp-client.configuration.arpclientconfigform.025")}</p>}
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
