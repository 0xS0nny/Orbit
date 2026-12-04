// orbit-app meter: the rack's power at the wall, from a Matter plug that measures it.
// Orbit joins the plug as one more controller (the plug stays in its own app too) and only
// reads it: this script sends no command, so the plug is never switched.
//
//   node meter.mjs pair CODE    join the plug with the code its app gives in pairing mode
//   node meter.mjs run          stay connected; every 10 s write ~/.orbit-app/meter.json
//   node meter.mjs forget       leave the plug again (it then forgets Orbit)
//
// meter.json: {"at": unix seconds, "watts": now, "avg": the last minute's mean, "volts", "amps",
// "kwh": the plug's own energy counter (what its app shows as used since it was switched on), "source"}.
// The keeper writes "avg" into the history once a minute.
import { writeFileSync, renameSync } from "node:fs";
import { homedir } from "node:os";
import { Environment } from "@matter/main";
import { BasicInformation, ElectricalEnergyMeasurement, ElectricalPowerMeasurement, GeneralCommissioning } from "@matter/main/clusters";
import { ManualPairingCodeCodec, QrPairingCodeCodec } from "@matter/main/types";
import { CommissioningController } from "@project-chip/matter.js";

const [mode, code] = process.argv.slice(2);
const environment = Environment.default;
environment.vars.set("storage.path", new URL("./store", import.meta.url).pathname);
environment.vars.set("log.level", "warn");
const controller = new CommissioningController({ environment: { environment, id: "orbit" }, autoConnect: false, adminFabricLabel: "Orbit" });
await controller.start();

// The plug, connected: its first device that measures power, and its name.
async function plug() {
  const [id] = controller.getCommissionedNodes();
  if (id === undefined) throw new Error("No plug is paired yet.");
  const node = await controller.getNode(id);
  if (!node.isConnected) node.connect();
  if (!node.initialized) await node.events.initialized;
  const device = node.getDevices().find(d => d.getClusterClient(ElectricalPowerMeasurement.Cluster));
  if (!device) throw new Error("This plug does not measure power.");
  const info = node.getRootClusterClient(BasicInformation.Cluster);
  const vendor = info ? await info.getVendorNameAttribute() : "";
  const product = info ? await info.getProductNameAttribute() : "";
  const source = product.toLowerCase().startsWith(vendor.toLowerCase()) ? product : `${vendor} ${product}`.trim();
  const energy = node.getDevices().map(d => d.getClusterClient(ElectricalEnergyMeasurement.Cluster)).find(Boolean) ?? null;
  return { id, power: device.getClusterClient(ElectricalPowerMeasurement.Cluster), energy, source: source || "a Matter plug" };
}

async function watts(power) {
  return Number(await power.getActivePowerAttribute(true)) / 1000;
}

try {
  if (mode === "pair") {
    const digits = (code ?? "").trim();
    const c = digits.startsWith("MT:") ? QrPairingCodeCodec.decode(digits)[0] : ManualPairingCodeCodec.decode(digits.replace(/[^0-9]/g, ""));
    const identifierData = c.shortDiscriminator !== undefined ? { shortDiscriminator: c.shortDiscriminator } : { longDiscriminator: c.discriminator };
    await controller.commissionNode({
      commissioning: { regulatoryLocation: GeneralCommissioning.RegulatoryLocationType.IndoorOutdoor, regulatoryCountryCode: "XX" },
      discovery: { identifierData, discoveryCapabilities: { onIpNetwork: true } },
      passcode: c.passcode,
    });
    const p = await plug();
    console.log(`Paired with ${p.source}: ${(await watts(p.power)).toFixed(1)} W now.`);
  } else if (mode === "forget") {
    const [id] = controller.getCommissionedNodes();
    if (id !== undefined) await controller.removeNode(id, true);
    console.log("The plug has forgotten Orbit.");
  } else if (mode === "run") {
    // A stop (systemctl stop, a restart) ends it at once: the connection is closed if that is
    // quick, else the process just ends (the plug notices by itself).
    let stopping = false;
    for (const signal of ["SIGTERM", "SIGINT"]) {
      process.on(signal, () => {
        stopping = true;
        setTimeout(() => process.exit(0), 3000).unref();
        controller.close().finally(() => process.exit(0));
      });
    }
    const file = `${homedir()}/.orbit-app/meter.json`;
    let p = null;
    const samples = [];
    while (!stopping) {
      try {
        p ??= await plug();
        const now = Date.now() / 1000;
        const w = await watts(p.power);
        samples.push([now, w]);
        while (samples.length && samples[0][0] < now - 60) samples.shift();
        const avg = samples.reduce((s, [, x]) => s + x, 0) / samples.length;
        // As the plug says them: voltage and current (mV, mA), and its energy counter (mWh).
        const volts = Number((await p.power.getVoltageAttribute?.(true)) ?? 0) / 1000;
        const amps = Number((await p.power.getActiveCurrentAttribute?.(true)) ?? 0) / 1000;
        let kwh = null;
        try {
          const c = p.energy ? await p.energy.getCumulativeEnergyImportedAttribute(true) : null;
          if (c && c.energy !== undefined && c.energy !== null) kwh = Number(c.energy) / 1e6;
        } catch { /* a plug without the counter: the watts alone */ }
        writeFileSync(`${file}.new`, JSON.stringify({ at: Math.round(now), watts: +w.toFixed(1), avg: +avg.toFixed(1), volts: +volts.toFixed(1), amps: +amps.toFixed(3), kwh: kwh === null ? null : +kwh.toFixed(4), source: p.source }) + "\n");
        renameSync(`${file}.new`, file);
      } catch (e) {
        // The plug away for a moment: what was written last ages, and the keeper stops using it.
        if (!stopping) console.error(`no reading: ${e?.message ?? e}`);
      }
      await new Promise(r => setTimeout(r, 10_000));
    }
  } else {
    console.error("use: node meter.mjs pair CODE | run | forget");
    process.exitCode = 2;
  }
} catch (e) {
  console.error(e?.message ?? String(e));
  process.exitCode = 1;
} finally {
  if (mode !== "run") await controller.close();
}
process.exit(process.exitCode ?? 0);
