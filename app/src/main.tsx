import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { App } from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { AppProviders } from "./context";
import { ToastProvider } from "./components/Toast";
import { createApi } from "./ipc";
import { Player } from "./player";
import "./styles/global.css";

const api = createApi();
const player = new Player();
const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 5_000, refetchOnWindowFocus: false, retry: false } },
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary>
      <QueryClientProvider client={queryClient}>
        <AppProviders api={api} player={player}>
          <ToastProvider>
            <App />
          </ToastProvider>
        </AppProviders>
      </QueryClientProvider>
    </ErrorBoundary>
  </StrictMode>,
);
