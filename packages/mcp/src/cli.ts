#!/usr/bin/env node
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";

import { createAndromedaMcpServer, createLazyClientManager } from "./server.js";

async function main(): Promise<void> {
  const manager = createLazyClientManager({
    caller: process.env.ANDROMEDA_CALLER?.trim() || "mcp",
    endpoint: process.env.ANDROMEDA_IPC_ENDPOINT?.trim() || undefined,
    daemonBin: process.env.ANDROMEDA_DAEMON_BIN?.trim() || undefined,
  });

  const server = createAndromedaMcpServer(manager.getClient);
  const transport = new StdioServerTransport();

  const shutdown = async () => {
    manager.close();
    await server.close();
    process.exit(0);
  };

  process.on("SIGINT", () => {
    void shutdown();
  });
  process.on("SIGTERM", () => {
    void shutdown();
  });

  await server.connect(transport);
}

main().catch((err) => {
  console.error("andromeda-mcp fatal error:", err);
  process.exit(1);
});

