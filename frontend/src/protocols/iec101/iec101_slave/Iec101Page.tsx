import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import Iec101Workspace from "./Iec101Workspace";
import {
  isIec101Config,
  sameIec101Config,
  validateIec101Config,
} from "./iec101-config.ts";

export default managedPage(
  Iec101Workspace,
  isIec101Config,
  sameIec101Config,
  validateIec101Config,
);
