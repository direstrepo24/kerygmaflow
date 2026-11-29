package com.kerygmaflow

import com.kerygmaflow.bridge.RustSessionBridge
import com.kerygmaflow.model.TemplateKind
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class RustFfiIntegrationTest {
    @Test
    fun kotlinBridgeCallsRealRustDylibAndProjectsVerses() {
        val tmpKfb = File.createTempFile("kerygma_test_", ".kfb")
        tmpKfb.delete()
        try {
            val bridge = RustSessionBridge(tmpKfb.absolutePath)
            assertEquals("RVR1960", bridge.state.translation)
            assertEquals(30, bridge.state.verseCount)
            assertEquals(4, bridge.state.scenes.size)

            // Trigger Scene 1 via spoken Spanish scripture range
            bridge.ingestTranscript("abramos en Efesios uno del veintidós al veintitrés")
            assertEquals(1, bridge.state.currentSceneIndex)
            val passage = bridge.state.activePassage
            assertNotNull(passage)
            assertEquals(2, passage.verses.size)
            assertEquals("Efesios 1:22–23", passage.referenceLabel)

            // Highlight keywords ONLY when preacher explicitly emphasizes them ("observemos...")
            bridge.ingestTranscript("observemos la palabra cabeza y la palabra iglesia")
            assertTrue(bridge.state.highlightedWords.isNotEmpty())

            // Switch live template via Rust core & persist preset in redb
            bridge.selectTemplate(TemplateKind.ExpositoryEditorial)
            assertEquals(TemplateKind.ExpositoryEditorial, bridge.state.theme.template)
            bridge.saveThemePreset("Culto Demo")
            assertTrue(bridge.state.presets.any { it.name == "Culto Demo" })

            // Start & stop local /stage WebSocket server + QR matrix
            bridge.toggleStageServer(port = 0)
            val srv = bridge.state.stageServer
            assertNotNull(srv)
            assertTrue(srv.url.endsWith("/stage"))
            assertTrue(srv.qrSize >= 21)

            // E2E: Import sermon outline -> CSR sermon subgraph -> project idea + manual query
            val mdFile = File(tmpKfb.parentFile, "sermon_e2e.md")
            mdFile.writeText("# Portada\nBienvenidos\n\n## El Buen Pastor\nSalmos 23:1-4\n")
            try {
                bridge.importSermonDocument(mdFile.absolutePath)
                assertEquals(2, bridge.state.scenes.size)
                assertTrue(bridge.state.sermonScopeSize > 0)

                // Two-tier autocomplete: presentation verses first, then full RVR1960 fallback
                bridge.updateSearchQuery("pastor")
                assertTrue(bridge.state.searchSuggestions.isNotEmpty())
                assertTrue(bridge.state.searchSuggestions.first().inSermon)

                // Manual projection of any verse
                assertTrue(bridge.manualProjectQuery("Juan 3:16"))
                assertEquals("Juan 3:16", bridge.state.activePassage?.referenceLabel)
            } finally {
                mdFile.delete()
            }

            bridge.stopStageServer()
        } finally {
            tmpKfb.delete()
            File(tmpKfb.parentFile, "kerygma.redb").delete()
        }
    }
}
