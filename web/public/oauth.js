// Where a server's sign-in page sends the browser back to: a window that the app opened
// for it. The address it came back with holds what the app needs to finish the sign-in,
// so it is handed to the app, which is waiting in the window this one was opened from,
// and this window closes. Nothing is kept here.
const channel = new BroadcastChannel("smaltino.oauth");
channel.postMessage({ url: location.href });
channel.close();
history.replaceState(null, "", location.pathname);
window.close();
