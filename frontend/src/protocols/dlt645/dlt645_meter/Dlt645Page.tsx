import "./style.css";
import { managedPage } from "../../../shared/ManagedRoleWorkspace";
import Dlt645Workspace from "./Dlt645Workspace";
import {
  isDlt645Config,
  sameDlt645Config,
  validateDlt645Config,
} from "./dlt645-config.ts";

export default managedPage(
  Dlt645Workspace,
  isDlt645Config,
  sameDlt645Config,
  validateDlt645Config,
);
