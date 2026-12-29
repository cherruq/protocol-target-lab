import "../common/style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import MailWorkspace from "../common/MailWorkspace";
import {
  isMailConfig,
  sameMailConfig,
  validateMailConfig,
  type MailSpec,
} from "../common/mail-config.ts";

export const POP_SPEC: MailSpec = {
  roleId: "pop_server",
  displayName: "POP3 Server",
  profile: "pop3",
  rfcLabel: "RFC 1939 POP3",
  scheme: "pop3",
  tlsScheme: "pop3s",
  starttlsCommand: "STLS",
  defaultPort: 110,
  defaultTlsPort: 995,
  path: "pop3",
  overviewGuideId: "pop_server.overview",
  verificationGuideId: "pop_server.verification",
  caseLabels: {
    BANNER_LOGIN: "横幅与登录（BANNER_LOGIN）",
    LIST_RETR: "列表与取信（LIST_RETR）",
    AUTH_REJECT: "鉴权/只读拦截（AUTH_REJECT）",
    TLS: "STLS + POP3S 校验（TLS）",
    WRITE_ROUNDTRIP: "删除与重置往返（WRITE_ROUNDTRIP）",
    ALL: "全部只读校验（ALL）",
  },
};

function PopWorkspace(
  props: Omit<Parameters<typeof MailWorkspace>[0], "spec">,
) {
  return <MailWorkspace spec={POP_SPEC} {...props} />;
}

export default managedPage(
  PopWorkspace,
  isMailConfig,
  sameMailConfig,
  validateMailConfig,
);
