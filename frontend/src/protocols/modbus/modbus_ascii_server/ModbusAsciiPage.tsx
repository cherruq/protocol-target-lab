import "../common/style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import ModbusServerWorkspace from "../common/ModbusServerWorkspace";
import {
  isModbusServerConfig,
  sameModbusServerConfig,
  validateModbusServerConfig,
  type ModbusServerSpec,
} from "../common/modbus-config.ts";

const SPEC: ModbusServerSpec = {
  displayName: "Modbus ASCII Server",
  framer: "ascii",
  scheme: "tcp",
  defaultPort: 5021,
  path: "modbus-ascii",
  transportLabel: "Modbus ASCII (TCP/PTY serial stream)",
  overviewGuideId: "modbus_ascii.overview",
  serialSymlink: "/run/protocol-target-lab/serial/modbus-ascii",
};

function ModbusAsciiWorkspace(
  props: Omit<Parameters<typeof ModbusServerWorkspace>[0], "spec">,
) {
  return <ModbusServerWorkspace spec={SPEC} {...props} />;
}

export default managedPage(
  ModbusAsciiWorkspace,
  isModbusServerConfig,
  sameModbusServerConfig,
  validateModbusServerConfig,
);
