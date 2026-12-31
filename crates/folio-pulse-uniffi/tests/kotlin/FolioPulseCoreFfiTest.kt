import java.io.File
import kotlin.math.abs
import kotlin.system.exitProcess
import uniffi.folio_pulse_uniffi.FfiAllocationMode
import uniffi.folio_pulse_uniffi.FfiAppSettings
import uniffi.folio_pulse_uniffi.FfiAssetType
import uniffi.folio_pulse_uniffi.FfiDcaStatus
import uniffi.folio_pulse_uniffi.FfiPurchaseInputMode
import uniffi.folio_pulse_uniffi.FfiRecordPurchaseInput
import uniffi.folio_pulse_uniffi.FfiSyncEventListener
import uniffi.folio_pulse_uniffi.FfiSyncServerEvent
import uniffi.folio_pulse_uniffi.FfiTimeframe
import uniffi.folio_pulse_uniffi.FfiTransactionKind
import uniffi.folio_pulse_uniffi.FolioPulseCore
import uniffi.folio_pulse_uniffi.FolioPulseException

private fun assertTrue(condition: Boolean, message: String) {
    if (!condition) {
        throw AssertionError(message)
    }
}

private fun <T> assertEq(expected: T, actual: T, label: String) {
    if (expected != actual) {
        throw AssertionError("$label: expected <$expected>, got <$actual>")
    }
}

private fun assertApprox(expected: Double, actual: Double, eps: Double, label: String) {
    if (abs(expected - actual) > eps) {
        throw AssertionError("$label: expected $expected (±$eps), got $actual")
    }
}

private inline fun <reified E : Throwable> assertThrows(label: String, block: () -> Unit): E {
    try {
        block()
    } catch (err: Throwable) {
        if (err is E) {
            return err
        }
        throw AssertionError(
            "$label: expected ${E::class.simpleName}, got ${err::class.simpleName}: ${err.message}",
            err,
        )
    }
    throw AssertionError("$label: expected ${E::class.simpleName}, but no exception was thrown")
}

private fun isHex64(value: String): Boolean {
    return value.length == 64 && value.all { it in '0'..'9' || it in 'a'..'f' }
}

private class TestRunner {
    private var passed = 0
    private var failed = 0

    fun run(name: String, block: () -> Unit) {
        try {
            block()
            passed += 1
            println("[PASS] $name")
        } catch (err: Throwable) {
            failed += 1
            System.err.println("[FAIL] $name: ${err.message}")
            err.printStackTrace(System.err)
        }
    }

    fun finish() {
        println("Kotlin UniFFI FFI test summary: $passed passed, $failed failed")
        if (failed > 0) {
            exitProcess(1)
        }
    }
}

fun main(args: Array<String>) {
    if (args.size != 5) {
        System.err.println(
            "usage: FolioPulseCoreFfiTestKt <freshRootDir> <seededDbPath> <seededKeyDir> <buyDateIso> <dcaDateIso>",
        )
        exitProcess(2)
    }

    val freshRootDir = args[0]
    val seededDbPath = args[1]
    val seededKeyDir = args[2]
    val buyDateIso = args[3]
    val dcaDateIso = args[4]

    val runner = TestRunner()

    runner.run("open_fresh_db_dashboard_settings_and_sync_status") {
        val freshDb = File(freshRootDir, "nested/db/folio_pulse.db")
        val freshKeys = File(freshRootDir, "nested/keys")

        FolioPulseCore.open(freshDb.absolutePath, freshKeys.absolutePath).use { core ->
            assertTrue(freshDb.exists(), "fresh db file should be created")
            assertTrue(freshKeys.isDirectory, "fresh key storage dir should be created")

            val snap = core.getDashboardSnapshot(FfiTimeframe.ALL, FfiAllocationMode.ASSET)
            assertEq(0, snap.holdings.size, "fresh holdings size")
            assertEq(0, snap.trackedAssets.size, "fresh trackedAssets size")
            assertApprox(0.0, snap.totalValueEur, 1e-9, "fresh totalValueEur")
            assertApprox(0.0, snap.totalInvestedEur, 1e-9, "fresh totalInvestedEur")

            val status = core.getSyncStatus()
            assertTrue(status.localDeviceId.isNotBlank(), "localDeviceId must not be blank")
            assertTrue(isHex64(status.localCertSha256), "localCertSha256 must be 64 lowercase hex chars")
            assertEq(null, status.listener, "fresh listener should be null")
            assertEq(0, status.peers.size, "fresh peers size")
            assertEq(0uL, status.totalPendingLocalChanges, "fresh totalPendingLocalChanges")

            val renamed = core.setDeviceName("Pixel 9 Kotlin FFI")
            assertEq("Pixel 9 Kotlin FFI", renamed.localDeviceName, "updated localDeviceName")

            val savedSettings = core.saveSettings(
                FfiAppSettings(
                    eulerpoolApiKey = "ep_kotlin_demo",
                    coingeckoApiKey = "cg_kotlin_demo",
                    hasEulerpoolApiKey = false,
                    hasCoingeckoApiKey = false,
                    cacheTtlMinutes = 360uL,
                    lanSyncEnabled = true,
                    lanSyncPort = 47832u,
                    lanSyncBindIp = "192.168.1.42",
                ),
            )
            assertTrue(savedSettings.hasEulerpoolApiKey, "hasEulerpoolApiKey should be true")
            assertTrue(savedSettings.hasCoingeckoApiKey, "hasCoingeckoApiKey should be true")
            assertEq(360uL, savedSettings.cacheTtlMinutes, "cacheTtlMinutes")
            assertTrue(savedSettings.lanSyncEnabled, "lanSyncEnabled")
            assertEq(47832u.toUShort(), savedSettings.lanSyncPort, "lanSyncPort")
            assertEq("192.168.1.42", savedSettings.lanSyncBindIp, "lanSyncBindIp")
        }
    }

    runner.run("error_propagation_and_strict_lan_policy") {
        val openErr = assertThrows<FolioPulseException.Validation>("open empty dbPath") {
            FolioPulseCore.open("", "")
        }
        assertTrue(openErr.detail.isNotBlank(), "Validation error detail must not be blank")
        assertTrue(openErr.message.isNotBlank(), "Validation Throwable.message must not be blank")

        val errDb = File(freshRootDir, "errors/folio_pulse.db")
        val errKeys = File(freshRootDir, "errors/keys")

        FolioPulseCore.open(errDb.absolutePath, errKeys.absolutePath).use { core ->
            assertThrows<FolioPulseException.Validation>("blank device name") {
                core.setDeviceName("   ")
            }
            assertThrows<FolioPulseException.NotFound>("lookup unknown asset") {
                core.lookupPriceOnDate("UNKNOWN", dcaDateIso)
            }
            assertThrows<FolioPulseException.NotFound>("recordPurchase missing asset") {
                core.recordPurchase(
                    input = FfiRecordPurchaseInput(
                        assetId = "MISSING",
                        dateIso = dcaDateIso,
                        inputMode = FfiPurchaseInputMode.BY_EUR_AMOUNT,
                        amountOrQuantity = 100.0,
                        manualUnitPriceEur = 100.0,
                        feeEur = 0.0,
                        notes = "",
                    ),
                    timeframe = FfiTimeframe.ALL,
                    allocationMode = FfiAllocationMode.ASSET,
                )
            }
            assertThrows<FolioPulseException.NotFound>("logDcaOccurrence missing asset") {
                core.logDcaOccurrence("MISSING", dcaDateIso, 100.0, FfiTimeframe.ALL, FfiAllocationMode.ASSET)
            }

            val publicBindErr = assertThrows<FolioPulseException.LanPolicy>("startLanListener 8.8.8.8") {
                core.startLanListener("8.8.8.8", 0u, null)
            }
            assertEq("8.8.8.8", publicBindErr.ip, "LanPolicy rejected IP")
            assertTrue(publicBindErr.reason.isNotBlank(), "LanPolicy reason must not be blank")

            assertThrows<FolioPulseException.LanPolicy>("startLanListener 127.0.0.1") {
                core.startLanListener("127.0.0.1", 0u, null)
            }
            assertThrows<FolioPulseException.Validation>("startLanListener DNS hostname") {
                core.startLanListener("localhost", 0u, null)
            }
            assertThrows<FolioPulseException.LanPolicy>("syncWithPeer public IP") {
                core.syncWithPeer("peer-1", "1.1.1.1", 47832u)
            }
            assertThrows<FolioPulseException.Validation>("syncWithPeer port 0") {
                core.syncWithPeer("peer-1", "192.168.1.42", 0u)
            }

            val fp = "a".repeat(64)
            val tok = "b".repeat(43)
            val publicUri = "foliopulse://pair?v=1&id=desk-1&fp=$fp&tok=$tok&port=47832&ips=8.8.8.8&name=Desk"
            assertThrows<FolioPulseException.LanPolicy>("pairWithQrPayload public IP") {
                core.pairWithQrPayload(publicUri, "Android")
            }
        }
    }

    runner.run("seeded_dashboard_record_purchase_log_dca_and_cached_refresh") {
        FolioPulseCore.open(seededDbPath, seededKeyDir).use { core ->
            val initial = core.getDashboardSnapshot(FfiTimeframe.ALL, FfiAllocationMode.ASSET)
            assertEq(2, initial.trackedAssets.size, "initial trackedAssets size")

            val trackedEtf = initial.trackedAssets.firstOrNull { it.id == "IE00B4L5Y983" }
                ?: throw AssertionError("expected tracked ETF IE00B4L5Y983")
            val trackedBtc = initial.trackedAssets.firstOrNull { it.id == "BTC" }
                ?: throw AssertionError("expected tracked asset BTC")
            assertEq(FfiAssetType.ETF, trackedEtf.assetType, "ETF assetType")
            assertEq(FfiAssetType.BITCOIN, trackedBtc.assetType, "BTC assetType")

            assertEq(1, initial.dcaSchedule.size, "initial dcaSchedule size")
            val initialDca = initial.dcaSchedule.single()
            assertTrue(initialDca.isDueOrOverdue, "initial DCA should be due today")
            assertEq(FfiDcaStatus.DueToday, initialDca.status, "initial DCA status")

            val pricePoint = core.lookupPriceOnDate("IE00B4L5Y983", buyDateIso)
            assertEq(buyDateIso, pricePoint.dateIso, "looked-up price dateIso")
            assertApprox(100.0, pricePoint.priceEur, 1e-9, "looked-up ETF priceEur")

            val afterEtfBuy = core.recordPurchase(
                input = FfiRecordPurchaseInput(
                    assetId = "IE00B4L5Y983",
                    dateIso = buyDateIso,
                    inputMode = FfiPurchaseInputMode.BY_EUR_AMOUNT,
                    amountOrQuantity = 500.0,
                    manualUnitPriceEur = null,
                    feeEur = 1.0,
                    notes = "Kotlin FFI ETF buy",
                ),
                timeframe = FfiTimeframe.ALL,
                allocationMode = FfiAllocationMode.ASSET,
            )
            assertEq(1, afterEtfBuy.holdings.size, "holdings after ETF buy")
            assertApprox(5.0, afterEtfBuy.holdings.single().quantity, 1e-9, "ETF quantity")
            assertApprox(125.0, afterEtfBuy.holdings.single().currentPriceEur, 1e-9, "ETF currentPriceEur")
            assertApprox(625.0, afterEtfBuy.holdings.single().marketValueEur, 1e-6, "ETF marketValueEur")
            assertApprox(625.0, afterEtfBuy.totalValueEur, 1e-6, "totalValueEur after ETF buy")
            assertTrue(afterEtfBuy.buyMarkers.isNotEmpty(), "buyMarkers should not be empty")
            assertTrue(afterEtfBuy.allocationSlices.isNotEmpty(), "allocationSlices should not be empty")

            val afterBtcBuy = core.recordPurchase(
                input = FfiRecordPurchaseInput(
                    assetId = "BTC",
                    dateIso = buyDateIso,
                    inputMode = FfiPurchaseInputMode.BY_QUANTITY,
                    amountOrQuantity = 0.01,
                    manualUnitPriceEur = 80000.0,
                    feeEur = 0.0,
                    notes = "Kotlin FFI BTC buy",
                ),
                timeframe = FfiTimeframe.ALL,
                allocationMode = FfiAllocationMode.ASSET_TYPE,
            )
            assertEq(2, afterBtcBuy.holdings.size, "holdings after BTC buy")
            assertEq(2, afterBtcBuy.allocationSlices.size, "asset-type allocation slices")

            val allTxs = core.listTransactions(null)
            assertEq(2, allTxs.size, "total transactions")
            val btcTx = core.listTransactions("BTC").single()
            assertEq("BTC", btcTx.assetDisplayCode, "BTC transaction display code")
            assertEq(FfiTransactionKind.BUY, btcTx.kind, "BTC transaction kind")

            val afterDca = core.logDcaOccurrence(
                assetId = "IE00B4L5Y983",
                effectiveDateIso = dcaDateIso,
                amountEur = 250.0,
                timeframe = FfiTimeframe.M1,
                allocationMode = FfiAllocationMode.CATEGORY,
            )
            val etfHolding = afterDca.holdings.firstOrNull { it.asset.id == "IE00B4L5Y983" }
                ?: throw AssertionError("expected ETF holding after DCA")
            assertApprox(7.0, etfHolding.quantity, 1e-9, "ETF quantity after DCA")
            assertEq(2, core.listTransactions("IE00B4L5Y983").size, "ETF transactions after DCA")
            assertTrue(!afterDca.dcaSchedule.single().isDueOrOverdue, "DCA should no longer be due")

            val refresh = core.refreshMarketData(false, FfiTimeframe.YTD, FfiAllocationMode.ASSET)
            assertEq(2uL, refresh.skippedCachedCount, "cached refresh skipped count")
            assertEq(0uL, refresh.refreshedCount, "cached refresh network count")

            val status = core.getSyncStatus()
            assertTrue(isHex64(status.localCertSha256), "seeded localCertSha256")
            assertEq(0, status.peers.size, "seeded peers size")
        }
    }

    runner.run("callback_interface_marshaling_smoke") {
        val cbDb = File(freshRootDir, "callback/folio_pulse.db")
        val cbKeys = File(freshRootDir, "callback/keys")
        val listener = object : FfiSyncEventListener {
            override fun onEvent(event: FfiSyncServerEvent) {
                // Intentionally no-op: verifies callback interface lowering across JNA.
            }
        }

        FolioPulseCore.open(cbDb.absolutePath, cbKeys.absolutePath).use { core ->
            val err = assertThrows<FolioPulseException.LanPolicy>("startLanListener with callback") {
                core.startLanListener("8.8.8.8", 0u, listener)
            }
            assertEq("8.8.8.8", err.ip, "callback LanPolicy rejected IP")
        }
    }

    runner.run("open_with_secret_key_sealing_and_fail_closed") {
        val sealedDb = File(freshRootDir, "sealed/folio_pulse.db")
        val sealedKeys = File(freshRootDir, "sealed/keys")
        val keyA = ByteArray(32) { 0x42.toByte() }
        val keyB = ByteArray(32) { 0x24.toByte() }

        assertThrows<FolioPulseException.Validation>("short secret key rejected") {
            FolioPulseCore.openWithSecretKey(sealedDb.absolutePath, sealedKeys.absolutePath, ByteArray(16))
        }

        val deviceId = FolioPulseCore.openWithSecretKey(
            sealedDb.absolutePath,
            sealedKeys.absolutePath,
            keyA,
        ).use { core ->
            core.saveSettings(
                FfiAppSettings(
                    eulerpoolApiKey = "ep_sealed_kotlin_ffi",
                    coingeckoApiKey = "cg_sealed_kotlin_ffi",
                    hasEulerpoolApiKey = true,
                    hasCoingeckoApiKey = true,
                    cacheTtlMinutes = 60uL,
                    lanSyncEnabled = true,
                    lanSyncPort = 47832u,
                    lanSyncBindIp = "",
                ),
            )
            core.getSyncStatus().localDeviceId
        }

        assertThrows<FolioPulseException.Storage>("wrong secret key fails closed") {
            FolioPulseCore.openWithSecretKey(sealedDb.absolutePath, sealedKeys.absolutePath, keyB)
        }
        assertThrows<FolioPulseException.Storage>("unsealed open fails closed on sealed DB") {
            FolioPulseCore.open(sealedDb.absolutePath, sealedKeys.absolutePath)
        }

        FolioPulseCore.openWithSecretKey(
            sealedDb.absolutePath,
            sealedKeys.absolutePath,
            keyA,
        ).use { reopened ->
            assertEq(deviceId, reopened.getSyncStatus().localDeviceId, "sealed deviceId preserved")
            val snap = reopened.getDashboardSnapshot(FfiTimeframe.ALL, FfiAllocationMode.ASSET)
            assertEq("ep_sealed_kotlin_ffi", snap.settings.eulerpoolApiKey, "unsealed eulerpool key")
            assertEq("cg_sealed_kotlin_ffi", snap.settings.coingeckoApiKey, "unsealed coingecko key")
        }
    }

    runner.finish()
}
