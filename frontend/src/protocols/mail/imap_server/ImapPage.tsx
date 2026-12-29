import "../common/style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import MailWorkspace from "../common/MailWorkspace";
import {
  isMailConfig,
  sameMailConfig,
  validateMailConfig,
  type MailSpec,
} from "../common/mail-config.ts";

export const IMAP_SPEC: MailSpec = {
  roleId: "imap_server",
  displayName: "IMAP Server",
  profile: "imap",
  rfcLabel: "RFC 3501 IMAP4rev1",
  scheme: "imap",
  tlsScheme: "imaps",
  starttlsCommand: "STARTTLS",
  defaultPort: 143,
  defaultTlsPort: 993,
  path: "imap",
  overviewGuideId: "imap_server.overview",
  verificationGuideId: "imap_server.verification",
  caseLabels: {
    BANNER_LOGIN: "横幅与登录（BANNER_LOGIN）",
    LIST_FETCH: "目录与取信（LIST_FETCH）",
    AUTH_REJECT: "鉴权/只读拦截（AUTH_REJECT）",
    TLS: "STARTTLS + IMAPS 校验（TLS）",
    WRITE_ROUNDTRIP: "追加与清理往返（WRITE_ROUNDTRIP）",
    ALL: "全部只读校验（ALL）",
  },
};

function ImapWorkspace(
  props: Omit<Parameters<typeof MailWorkspace>[0], "spec">,
) {
  return <MailWorkspace spec={IMAP_SPEC} {...props} />;
}

export default managedPage(
  ImapWorkspace,
  isMailConfig,
  sameMailConfig,
  validateMailConfig,
);
