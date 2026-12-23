import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import Iec104Workspace from "./Iec104Workspace";
import {
  isIec104Config,
  sameIec104Config,
  validateIec104Config,
} from "./iec104-config.ts";

export default managedPage(
  Iec104Workspace,
  isIec104Config,
  sameIec104Config,
  validateIec104Config,
);
