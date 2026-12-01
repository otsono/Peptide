// what every injection's Peptide-side script starts with: `Peptide`, and the names beside it.
// this runs in the script's own sandboxed frame, ahead of the interpreter (peptide_side.js) and
// the script. the frame talks to the app's page by messages, and the page talks to the game.

var ConnectionEvent = { OPEN: "OPEN", MESSAGE: "MESSAGE", CLOSE: "CLOSE" };
var Json = { parse: JSON.parse, stringify: JSON.stringify };

// listeners by type, the way every object here keeps them
function Listeners() {
  var byType = {};
  return {
    add: function (type, func) { (byType[type] = byType[type] || []).push(func); },
    remove: function (type, func) {
      byType[type] = (byType[type] || []).filter(function (f) { return f !== func; });
    },
    dispatch: function (type, data) {
      (byType[type] || []).slice().forEach(function (func) { func({ type: type, data: data }); });
    }
  };
}

// text that is JSON arrives as the value it spells; anything else as the text
function received(text) {
  try { return JSON.parse(text); } catch (notJson) { return text; }
}

// a connection to another program that looks after itself: it keeps trying until the other
// end is there, and tries again whenever the other end goes away. the app's page holds the
// socket (a sandboxed frame is not allowed one of its own); this is the script's handle on it
var connections = {};      // connection number -> its listeners and whether it is open
var nextConnection = 1;

function connect(address) {
  var number = nextConnection++;
  var connection = connections[number] = { listeners: Listeners(), open: false };
  parent.postMessage({ kind: "connect", connection: number, address: String(address) }, "*");

  return {
    addEventListener: connection.listeners.add,
    removeEventListener: connection.listeners.remove,
    isOpen: function () { return connection.open; },
    // text goes as it is, anything else as JSON. false when there is nobody to send to
    send: function (value) {
      if (!connection.open) return false;
      var text = typeof value === "string" ? value : JSON.stringify(value);
      parent.postMessage({ kind: "send", connection: number, text: text }, "*");
      return true;
    },
    close: function () {
      connection.open = false;
      parent.postMessage({ kind: "disconnect", connection: number }, "*");
    }
  };
}

// the page saying what happened on a connection
function heardFromConnection(message) {
  var connection = connections[message.connection];
  if (!connection) return;
  if (message.event === ConnectionEvent.OPEN) connection.open = true;
  if (message.event === ConnectionEvent.CLOSE) connection.open = false;
  var data = (message.event === ConnectionEvent.MESSAGE) ? received(message.text) : null;
  connection.listeners.dispatch(message.event, data);
}

var Peptide = (function () {
  var fromGame = Listeners();
  var waiting = {};        // request number -> the function waiting for the game's answer
  var nextRequest = 1;

  window.addEventListener("message", function (e) {
    var message = e.data || {};
    if (message.kind === "connection") heardFromConnection(message);
    if (message.kind === "told") fromGame.dispatch(message.channel, { text: message.text });
    if (message.kind === "ran" && waiting[message.request]) {
      waiting[message.request](message.answer);
      delete waiting[message.request];
    }
  });

  return {
    // what the game's scripts sent on a channel: event.data.text
    addEventListener: fromGame.add,
    removeEventListener: fromGame.remove,
    // run script in the game over Peptide's connection; func is handed the answer
    eval: function (script, func) {
      var request = nextRequest++;
      waiting[request] = func || function () {};
      parent.postMessage({ kind: "run", request: request, script: String(script) }, "*");
    },
    // a line in the injection's own panel on the debugger screen
    log: function (msg) { parent.postMessage({ kind: "show", text: String(msg) }, "*"); },
    // as a Fraymakers timer: every `interval` frames (60 a second), `repeats` times, 0 for ever
    addTimer: function (interval, repeats, func) {
      var left = repeats;
      var id = setInterval(function () {
        func();
        if (repeats > 0 && --left <= 0) clearInterval(id);
      }, interval * 1000 / 60);
      return id;
    },
    removeTimer: function (id) { clearInterval(id); },
    // a connection to another program on a WebSocket address
    connect: connect
  };
})();

window.onerror = function (message) { Peptide.log("error: " + message); };
