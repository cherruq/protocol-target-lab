import {
  useEffect,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type ComponentType,
} from "react";
import {
  lifecycleOutcome,
  type Pending,
  type Result,
  type Feedback,
} from "./lifecycle";
import type { PageProps } from "../framework/page";
import { roleStatusDisplay } from "../framework/role-navigation";
import RoleLogs from "./RoleLogs";
import { invokeRole, submitRole } from "../framework/role-api";

export type ManagedWorkspace<C> = {
  id: string;
  role_id: string;
  status: string;
  enabled: boolean;
  config: C;
  applied_config: C | null;
  error: string | null;
  container_id: string | null;
  current_operation: unknown;
  last_result: Result | null;
};
type Operation = "start" | "stop" | "restart";
type ViewProps<C> = {
  instance: ManagedWorkspace<C>;
  status: ReactNode;
  draft: C;
  dirty: boolean;
  disconnected: boolean;
  locked: boolean;
  busy: string;
  feedback: Feedback | null;
  logs: ReactNode;
  onEdit: (next: C) => void;
  onSave: (e: FormEvent) => void;
  onOperate: (op: Operation) => void;
};
export function managedPage<C>(
  View: ComponentType<ViewProps<C>>,
  valid: (value: unknown) => value is C,
  same: (left: C, right: C) => boolean,
  validate: (value: C) => void,
) {
  return function Page(props: PageProps) {
    const workspace = props.descriptor.workspace as ManagedWorkspace<C> | null;
    if (
      !workspace ||
      workspace.role_id !== props.descriptor.role_id ||
      !valid(workspace.config) ||
      (workspace.applied_config !== null && !valid(workspace.applied_config))
    )
      return (
        <p className="banner error" role="alert">
          工作区不可用或配置无效。
        </p>
      );
    return (
      <Managed
        key={workspace.id}
        {...props}
        workspace={workspace}
        View={View}
        same={same}
        validate={validate}
      />
    );
  };
}

function Managed<C>({
  descriptor,
  workspace,
  disconnected,
  onRefresh,
  View,
  same,
  validate,
}: PageProps & {
  workspace: ManagedWorkspace<C>;
  View: ComponentType<ViewProps<C>>;
  same: (a: C, b: C) => boolean;
  validate: (v: C) => void;
}) {
  const role = descriptor.role_id;
  const submitting = useRef(false);
  const [edited, setEdited] = useState<C | null>(null);
  const draft = edited ?? workspace.config;
  const dirty = edited !== null && !same(edited, workspace.config);
  const [busy, setBusy] = useState("");
  const [pending, setPending] = useState<Pending | null>(null);
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  useEffect(() => {
    // A failed or superseded refresh must not roll the editor back to the
    // pre-save value. Release the local copy once the catalog catches up.
    if (edited !== null && !dirty) setEdited(null);
  }, [edited, dirty]);
  useEffect(() => {
    if (!pending || workspace.current_operation) return;
    const outcome = lifecycleOutcome(
      pending,
      workspace.last_result,
      descriptor.session_id,
    );
    if (!outcome) return;
    setFeedback(outcome);
    setPending(null);
  }, [
    pending,
    workspace.current_operation,
    workspace.last_result,
    descriptor.session_id,
  ]);
  function edit(next: C) {
    setEdited(next);
    setFeedback(null);
  }
  const locked =
    disconnected ||
    !descriptor.available ||
    Boolean(busy || pending || workspace.current_operation);
  async function save(event: FormEvent) {
    event.preventDefault();
    if (locked || submitting.current) return;
    submitting.current = true;
    setBusy("save");
    setFeedback(null);
    try {
      validate(draft);
      await invokeRole(role, "configure", draft);
      await onRefresh();
      setFeedback({
        kind: "success",
        message: "配置已保存，启动或重启后应用。",
      });
    } catch (error) {
      setFeedback({ kind: "error", message: (error as Error).message });
    } finally {
      submitting.current = false;
      setBusy("");
    }
  }
  async function operate(kind: Operation) {
    if (locked || submitting.current) return;
    submitting.current = true;
    setBusy(kind);
    setFeedback(null);
    try {
      await submitRole(role, kind);
      setPending({
        kind,
        previous: workspace.last_result?.operation_id,
        session: descriptor.session_id,
      });
      await onRefresh();
    } catch (error) {
      setFeedback({ kind: "error", message: (error as Error).message });
    } finally {
      submitting.current = false;
      setBusy("");
    }
  }
  const workspaceState = roleStatusDisplay(
    workspace.status,
    Boolean(workspace.error),
  );
  const status: ReactNode = (
    <span className={`subtle-pill is-${workspaceState.tone}`}>
      <span
        className={`status-dot is-${workspaceState.tone}`}
        aria-hidden="true"
      />
      {workspaceState.label}
    </span>
  );
  const logs = (
    <RoleLogs
      key={JSON.stringify([descriptor.session_id, workspace.container_id])}
      role={role}
      active={workspace.status === "running" && !disconnected}
    />
  );

  return (
    <View
      instance={workspace}
      status={status}
      draft={draft}
      dirty={dirty}
      disconnected={disconnected}
      locked={locked}
      busy={busy || pending?.kind || ""}
      feedback={feedback}
      onEdit={edit}
      onSave={save}
      onOperate={operate}
      logs={logs}
    />
  );
}
