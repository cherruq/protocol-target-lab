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
  displayName: "Modbus RTU Server",
  framer: "rtu",
  scheme: "tcp",
  defaultPort: 5020,
  path: "modbus-rtu",
  transportLabel: "Modbus RTU (TCP/PTY serial stream)",
  overviewGuideId: "modbus_rtu.overview",
  serialSymlink: "/run/protocol-target-lab/serial/modbus-rtu",
};

function ModbusRtuWorkspace(
  props: Omit<Parameters<typeof ModbusServerWorkspace>[0], "spec">,
) {
  return <ModbusServerWorkspace spec={SPEC} {...props} />;
}

export default managedPage(
  ModbusRtuWorkspace,
  isModbusServerConfig,
  sameModbusServerConfig,
  validateModbusServerConfig,
);
