import "./style.css";
import View from "./HttpClientWorkspace";
import type { PageProps } from "../../../framework/page";
export default function Page({
  descriptor,
  onRefresh,
  disconnected,
}: PageProps) {
  return (
    <View
      role_id={descriptor.role_id}
      onRunChange={onRefresh}
      unavailable={disconnected || !descriptor.available}
    />
  );
}
