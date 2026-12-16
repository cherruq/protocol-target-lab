import type { ComponentType } from "react";
import type { PageProps } from "./framework/page";
import Server from "./protocols/http/http_server/ServerPage";
import Client from "./protocols/http/http_client/ClientPage";
import Peer from "./protocols/bfd/bfd_peer/BfdPage";

export const pages: Record<string, ComponentType<PageProps>> = {
  "http_server": Server,
  "http_client": Client,
  "bfd_peer": Peer,
};
if (import.meta.env.MODE === "test-role") {
  const { default: Counter } = await import("./protocols/counter/test_counter/CounterPage");
  pages["test_counter"] = Counter;
}
if (import.meta.env.MODE === "test-pair") {
  const { default: PairClient } = await import("./protocols/test_pair/test_pair_client/Page");
  const { default: PairServer } = await import("./protocols/test_pair/test_pair_server/Page");
  pages["test_pair_client"] = PairClient;
  pages["test_pair_server"] = PairServer;
}
