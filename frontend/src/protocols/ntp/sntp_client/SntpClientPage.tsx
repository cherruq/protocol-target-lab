import "../common/style.css";
import NtpClientWorkspace from "../common/NtpClientWorkspace";
import type { NtpClientSpec } from "../common/ntp-client.ts";
import type { PageProps } from "../../../framework/page";

const SPEC: NtpClientSpec = {
  displayName: "SNTP Client",
  profile: "sntp",
  rfcLabel: "RFC 4330 SNTPv4",
  allowedVersions: [3, 4],
  defaultVersion: 4,
  defaultPort: 123,
  requestHeading: "SNTP 单播时间查询",
  subtitle:
    "请求由无特权只读容器中的 ntplib 0.4.0 客户端发出（支持 RFC 4330 SNTP v3 / v4 单播应答校验）。",
};

export default function SntpClientPage({
  descriptor,
  onRefresh,
  disconnected,
}: PageProps) {
  return (
    <NtpClientWorkspace
      spec={SPEC}
      role_id={descriptor.role_id}
      onRunChange={onRefresh}
      unavailable={disconnected || !descriptor.available}
    />
  );
}
