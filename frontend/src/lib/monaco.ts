import { loader } from "@monaco-editor/react";
import * as monaco from "monaco-editor";

/**
 * Use the locally bundled monaco instead of the CDN loader that
 * `@monaco-editor/react` reaches for by default. This module is imported by
 * every `CodeEditor` before it renders, so `loader.config` is applied in time.
 */
loader.config({ monaco });

type MonacoEnvironmentShim = {
  getWorker?: (moduleId: string, label: string) => Worker;
};

/**
 * Monaco spins up language workers (json/ts/css/html) for validation and
 * completions. We only need syntax highlighting, which Monarch tokenization
 * does on the main thread, so those get an inert local worker. The generic
 * editor worker is real: the history diff view needs it. This keeps Monaco
 * from trying to fetch a worker from a CDN and keeps the bundle self-contained.
 * Guarded for SSR: client components are still evaluated on the server.
 */
function configureWorkers() {
  if (typeof window === "undefined") return;
  const scope = globalThis as typeof globalThis & {
    MonacoEnvironment?: MonacoEnvironmentShim;
  };
  if (!scope.MonacoEnvironment) scope.MonacoEnvironment = {};
  const environment = scope.MonacoEnvironment;
  if (!environment.getWorker) {
    environment.getWorker = (_moduleId, label) => {
      // The diff view computes differences in the editor worker; bundle it
      // locally. Language workers (json/ts/css/html) stay inert.
      if (label === "editorWorkerService") {
        return new Worker(
          new URL("monaco-editor/editor/editor.worker.js", import.meta.url),
          { type: "module" },
        );
      }
      const noop = () => {};
      return {
        onmessage: null,
        onerror: null,
        postMessage: noop,
        terminate: noop,
        addEventListener: noop,
        removeEventListener: noop,
        dispatchEvent: () => false,
      } as unknown as Worker;
    };
  }
}

configureWorkers();

export { monaco };
