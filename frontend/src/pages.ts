import type { ComponentType } from "react";
import type { PageProps } from "./framework/page";
import Server from "./roles/http_server/ServerPage";
import Client from "./roles/http_client/ClientPage";
import Peer from "./roles/bfd_peer/BfdPage";

export const pages: Record<string, ComponentType<PageProps>> = {
  "http_server": Server,
  "http_client": Client,
  "bfd_peer": Peer,
};
if (import.meta.env.MODE === "test-role") {
  const { default: Counter } = await import("./roles/test_counter/CounterPage");
  pages["test_counter"] = Counter;
}
