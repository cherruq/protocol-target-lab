import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import MqttSnWorkspace from "./MqttSnWorkspace";
import {
  isMqttSnConfig,
  sameMqttSnConfig,
  validateMqttSnConfig,
} from "./mqtt-sn-config.ts";

export default managedPage(
  MqttSnWorkspace,
  isMqttSnConfig,
  sameMqttSnConfig,
  validateMqttSnConfig,
);
