// Phone: "Will eSync work on this phone?" eSync runs on any Android 8+ phone;
// this lists the few things a phone may lack (Google Play services, a speech
// voice, a battery saver that stops music) with the reason and the fix.
import { useEffect, useState } from "react";
import { Alert, Box, Button, Stack, Typography } from "@mui/material";
import CheckIcon from "@mui/icons-material/CheckCircleRounded";
import WarnIcon from "@mui/icons-material/ErrorRounded";
import { android, phoneCheck, PhoneCheck } from "../platform";

/** The check, fresh each time the app comes back into view (after a fix in Settings). */
export function usePhoneCheck(): PhoneCheck | null {
  const [check, setCheck] = useState<PhoneCheck | null>(() => phoneCheck());
  useEffect(() => {
    const again = () => { if (!document.hidden) setCheck(phoneCheck()); };
    document.addEventListener("visibilitychange", again);
    return () => document.removeEventListener("visibilitychange", again);
  }, []);
  return check;
}

export function PhoneCheckList() {
  const check = usePhoneCheck();
  if (!check) {
    return <Typography variant="body2" color="text.secondary">Update eSync to see what works on this phone.</Typography>;
  }
  const problems = check.items.filter((i) => !i.ok);
  return (
    <Stack spacing={1.5}>
      <Typography variant="body2" color="text.secondary">
        {check.phone}, Android {check.android}.{" "}
        {problems.length === 0
          ? "Everything in eSync works on this phone."
          : `eSync runs on any phone with Android 8 or newer. ${problems.length === 1 ? "One thing needs" : `${problems.length} things need`} a look here.`}
      </Typography>
      {[...problems, ...check.items.filter((i) => i.ok)].map((i) => (
        <Stack key={i.id} direction="row" spacing={1.5} alignItems="flex-start">
          {i.ok ? <CheckIcon color="success" fontSize="small" sx={{ mt: 0.25 }} /> : <WarnIcon color="warning" fontSize="small" sx={{ mt: 0.25 }} />}
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography variant="body2" sx={{ fontWeight: 600 }}>{i.title}</Typography>
            <Typography variant="body2" color="text.secondary">{i.why}</Typography>
          </Box>
          {!i.ok && i.fix && (
            <Button size="small" variant="outlined" onClick={() => android?.phoneFix?.(i.fix)} sx={{ flexShrink: 0 }}>{i.fixLabel || "Fix"}</Button>
          )}
        </Stack>
      ))}
    </Stack>
  );
}

const SEEN_KEY = "esync-phone-check-seen";

/** Home: a one-line note when something on this phone needs a look (until it's been seen). */
export function PhoneCheckNotice({ openSettings }: { openSettings: () => void }) {
  const check = usePhoneCheck();
  const problems = check?.items.filter((i) => !i.ok) ?? [];
  const key = problems.map((i) => i.id).sort().join(",");
  const [seen, setSeen] = useState(() => localStorage.getItem(SEEN_KEY) ?? "");
  if (problems.length === 0 || seen === key) return null;
  const dismiss = () => { localStorage.setItem(SEEN_KEY, key); setSeen(key); };
  return (
    <Alert severity="warning" variant="outlined"
      action={<Stack direction="row"><Button size="small" color="inherit" onClick={() => { dismiss(); openSettings(); }}>See why</Button>
        <Button size="small" color="inherit" onClick={dismiss}>Hide</Button></Stack>}>
      {problems.length === 1 ? problems[0].title : `${problems.length} things on this phone need a look`}
    </Alert>
  );
}
