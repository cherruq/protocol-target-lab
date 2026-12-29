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
  displayName: "Modbus RTU over TCP Server",
  framer: "rtu",
  scheme: "modbus+rtu",
  defaultPort: 502,
  path: "modbus-rtu-over-tcp",
  transportLabel: "Modbus RTU over TCP (CRC-16)",
  overviewGuideId: "modbus_rtu_over_tcp.overview",
};

function ModbusRtuOverTcpWorkspace(
  props: Omit<Parameters<typeof ModbusServerWorkspace>[0], "spec">,
) {
  return <ModbusServerWorkspace spec={SPEC} {...props} />;
}

export default managedPage(
  ModbusRtuOverTcpWorkspace,
  isModbusServerConfig,
  sameModbusServerConfig,
  validateModbusServerConfig,
);
