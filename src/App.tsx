import { AppProvider, useApp } from "./state/AppContext";
import { Sidebar } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { Toasts } from "./components/Toasts";
import { LivePage } from "./pages/LivePage";
import { ImportPage } from "./pages/ImportPage";
import { EditorPage } from "./pages/EditorPage";
import { HistoryPage } from "./pages/HistoryPage";
import { ModelsPage } from "./pages/ModelsPage";
import { SettingsPage } from "./pages/SettingsPage";

function MainShell() {
  const { route } = useApp();

  return (
    <div className="app-shell">
      <TitleBar />
      <div className="app-body">
        <Sidebar />
        <main className="app-main">
          <div className="app-scroll" key={route}>
            {route === "live" ? <LivePage /> : null}
            {route === "import" ? <ImportPage /> : null}
            {route === "editor" ? <EditorPage /> : null}
            {route === "history" ? <HistoryPage /> : null}
            {route === "models" ? <ModelsPage /> : null}
            {route === "settings" ? <SettingsPage /> : null}
          </div>
        </main>
      </div>
      <Toasts />
    </div>
  );
}

export function App() {
  return (
    <AppProvider>
      <MainShell />
    </AppProvider>
  );
}
