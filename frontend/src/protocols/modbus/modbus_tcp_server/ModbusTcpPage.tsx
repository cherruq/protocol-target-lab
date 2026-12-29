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
  displayName: "Modbus TCP Server",
  framer: "socket",
  scheme: "modbus",
  defaultPort: 502,
  path: "modbus-tcp",
  transportLabel: "Modbus TCP (MBAP)",
  overviewGuideId: "modbus_tcp.overview",
};

function ModbusTcpWorkspace(
  props: Omit<Parameters<typeof ModbusServerWorkspace>[0], "spec">,
) {
  return <ModbusServerWorkspace spec={SPEC} {...props} />;
}

export default managedPage(
  ModbusTcpWorkspace,
  isModbusServerConfig,
  sameModbusServerConfig,
  validateModbusServerConfig,
);
