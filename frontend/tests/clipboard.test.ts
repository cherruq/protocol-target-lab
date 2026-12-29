import assert from "node:assert/strict";
import { test } from "node:test";
import {
  CLIPBOARD_COPY_ERROR,
  copyTextToClipboard,
} from "../src/shared/clipboard.ts";

type FocusOptionsArg = { preventScroll?: boolean } | undefined;

type FakeTextarea = {
  value: string;
  attributes: Record<string, string>;
  style: Record<string, string>;
  focusCalls: FocusOptionsArg[];
  selected: boolean;
  selectionRange: [number, number] | null;
  removed: boolean;
  setAttribute: (name: string, value: string) => void;
  focus: (options?: FocusOptionsArg) => void;
  select: () => void;
  setSelectionRange: (start: number, end: number) => void;
  remove: () => void;
};

class FakeHTMLElement {
  focusCalls: FocusOptionsArg[] = [];
  focus(options?: FocusOptionsArg) {
    this.focusCalls.push(options);
  }
}

function withStubbedGlobals<T>(
  stubs: {
    navigator?: unknown;
    document?: unknown;
    HTMLElement?: unknown;
  },
  run: () => Promise<T>,
): Promise<T> {
  const originalNavigator = Object.getOwnPropertyDescriptor(
    globalThis,
    "navigator",
  );
  const originalDocument = Object.getOwnPropertyDescriptor(
    globalThis,
    "document",
  );
  const originalHTMLElement = Object.getOwnPropertyDescriptor(
    globalThis,
    "HTMLElement",
  );
  Object.defineProperty(globalThis, "navigator", {
    value: stubs.navigator,
    configurable: true,
    writable: true,
  });
  Object.defineProperty(globalThis, "document", {
    value: stubs.document,
    configurable: true,
    writable: true,
  });
  if ("HTMLElement" in stubs) {
    Object.defineProperty(globalThis, "HTMLElement", {
      value: stubs.HTMLElement,
      configurable: true,
      writable: true,
    });
  }
  return run().finally(() => {
    if (originalNavigator) {
      Object.defineProperty(globalThis, "navigator", originalNavigator);
    } else {
      delete (globalThis as Record<string, unknown>).navigator;
    }
    if (originalDocument) {
      Object.defineProperty(globalThis, "document", originalDocument);
    } else {
      delete (globalThis as Record<string, unknown>).document;
    }
    if ("HTMLElement" in stubs) {
      if (originalHTMLElement) {
        Object.defineProperty(globalThis, "HTMLElement", originalHTMLElement);
      } else {
        delete (globalThis as Record<string, unknown>).HTMLElement;
      }
    }
  });
}

function makeFakeDocument(
  execResult: boolean | Error,
  activeElement: unknown = null,
) {
  const created: FakeTextarea[] = [];
  const appended: FakeTextarea[] = [];
  const doc = {
    activeElement,
    body: {
      appendChild(el: FakeTextarea) {
        appended.push(el);
        return el;
      },
    },
    createElement(tag: string) {
      assert.equal(tag, "textarea");
      const el: FakeTextarea = {
        value: "",
        attributes: {},
        style: {},
        focusCalls: [],
        selected: false,
        selectionRange: null,
        removed: false,
        setAttribute(name: string, value: string) {
          this.attributes[name] = value;
        },
        focus(options?: FocusOptionsArg) {
          this.focusCalls.push(options);
        },
        select() {
          this.selected = true;
        },
        setSelectionRange(start: number, end: number) {
          this.selectionRange = [start, end];
        },
        remove() {
          this.removed = true;
        },
      };
      created.push(el);
      return el;
    },
    execCommand(command: string) {
      assert.equal(command, "copy");
      if (execResult instanceof Error) {
        throw execResult;
      }
      return execResult;
    },
  };
  return { doc, created, appended };
}

test("copyTextToClipboard uses navigator.clipboard.writeText when available", async () => {
  const written: string[] = [];
  await withStubbedGlobals(
    {
      navigator: {
        clipboard: {
          async writeText(text: string) {
            written.push(text);
          },
        },
      },
      document: undefined,
    },
    async () => {
      await copyTextToClipboard("curl http://192.168.10.102:18090/ok");
    },
  );
  assert.deepEqual(written, ["curl http://192.168.10.102:18090/ok"]);
});

test("copyTextToClipboard falls back to readonly textarea + execCommand on non-HTTPS LAN", async () => {
  const { doc, created, appended } = makeFakeDocument(true);
  await withStubbedGlobals(
    {
      navigator: {},
      document: doc,
    },
    async () => {
      await copyTextToClipboard("plabctl describe http_server");
    },
  );
  assert.equal(created.length, 1);
  assert.equal(appended.length, 1);
  assert.equal(created[0].value, "plabctl describe http_server");
  assert.equal(created[0].attributes.readonly, "");
  assert.deepEqual(created[0].focusCalls, [{ preventScroll: true }]);
  assert.equal(created[0].selected, true);
  assert.deepEqual(created[0].selectionRange, [
    0,
    "plabctl describe http_server".length,
  ]);
  assert.equal(created[0].removed, true);
});

test("copyTextToClipboard restores previously focused element with preventScroll on success and failure", async () => {
  const prevSuccess = new FakeHTMLElement();
  const { doc: docOk, created: createdOk } = makeFakeDocument(
    true,
    prevSuccess,
  );
  await withStubbedGlobals(
    {
      navigator: {},
      document: docOk,
      HTMLElement: FakeHTMLElement,
    },
    async () => {
      await copyTextToClipboard("plabctl invoke dns_server");
    },
  );
  assert.deepEqual(createdOk[0].focusCalls, [{ preventScroll: true }]);
  assert.deepEqual(prevSuccess.focusCalls, [{ preventScroll: true }]);
  assert.equal(createdOk[0].removed, true);

  const prevFail = new FakeHTMLElement();
  const { doc: docFail, created: createdFail } = makeFakeDocument(
    false,
    prevFail,
  );
  await withStubbedGlobals(
    {
      navigator: {},
      document: docFail,
      HTMLElement: FakeHTMLElement,
    },
    async () => {
      await assert.rejects(
        () => copyTextToClipboard("plabctl invoke dns_server"),
        new Error(CLIPBOARD_COPY_ERROR),
      );
    },
  );
  assert.deepEqual(createdFail[0].focusCalls, [{ preventScroll: true }]);
  assert.deepEqual(prevFail.focusCalls, [{ preventScroll: true }]);
  assert.equal(createdFail[0].removed, true);
});

test("copyTextToClipboard falls back when navigator.clipboard.writeText rejects", async () => {
  const { doc, created } = makeFakeDocument(true);
  await withStubbedGlobals(
    {
      navigator: {
        clipboard: {
          async writeText() {
            throw new Error("NotAllowedError");
          },
        },
      },
      document: doc,
    },
    async () => {
      await copyTextToClipboard("dig @127.0.0.1 example.test");
    },
  );
  assert.equal(created.length, 1);
  assert.equal(created[0].value, "dig @127.0.0.1 example.test");
  assert.equal(created[0].removed, true);
});

test("copyTextToClipboard fails fast and cleans up when execCommand returns false", async () => {
  const { doc, created } = makeFakeDocument(false);
  await withStubbedGlobals(
    {
      navigator: {},
      document: doc,
    },
    async () => {
      await assert.rejects(
        () => copyTextToClipboard("echo test"),
        new Error(CLIPBOARD_COPY_ERROR),
      );
    },
  );
  assert.equal(created.length, 1);
  assert.equal(created[0].removed, true);
});

test("copyTextToClipboard fails fast and cleans up when both methods throw", async () => {
  const { doc, created } = makeFakeDocument(new Error("copy blocked"));
  await withStubbedGlobals(
    {
      navigator: {
        clipboard: {
          async writeText() {
            throw new Error("denied");
          },
        },
      },
      document: doc,
    },
    async () => {
      await assert.rejects(
        () => copyTextToClipboard("echo fail"),
        new Error(CLIPBOARD_COPY_ERROR),
      );
    },
  );
  assert.equal(created.length, 1);
  assert.equal(created[0].removed, true);
});

test("copyTextToClipboard fails fast when neither clipboard nor document is available", async () => {
  await withStubbedGlobals(
    {
      navigator: undefined,
      document: undefined,
    },
    async () => {
      await assert.rejects(
        () => copyTextToClipboard("echo none"),
        new Error(CLIPBOARD_COPY_ERROR),
      );
    },
  );
});
