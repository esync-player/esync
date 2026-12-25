// The phone and tablet app. (The computer's windows are in src/desktop.)
import Shell from "./Shell";
import PhoneApp from "./phone/PhoneApp";
import WelcomeDialog from "./components/WelcomeDialog";
import WhatsNew from "./components/WhatsNew";

export type { Notify, ThemePref } from "./Shell";

export default function App() {
  return (
    <Shell>
      {({ settings, updateSettings, notify, themePref, setThemePref }) => (
        <>
          <PhoneApp settings={settings} onSettings={updateSettings} notify={notify} themePref={themePref} onThemeChange={setThemePref} />
          {settings && !settings.welcomed && <WelcomeDialog settings={settings} onDone={(s) => { updateSettings(s); }} />}
          <WhatsNew settings={settings} />
        </>
      )}
    </Shell>
  );
}
