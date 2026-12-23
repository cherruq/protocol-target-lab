import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import MqttWorkspace from "./MqttWorkspace";
import {
  isMqttConfig,
  sameMqttConfig,
  validateMqttConfig,
} from "./mqtt-config.ts";

export default managedPage(
  MqttWorkspace,
  isMqttConfig,
  sameMqttConfig,
  validateMqttConfig,
);
