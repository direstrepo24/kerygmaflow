package com.kerygmaflow.android

import android.app.Presentation
import android.content.Context
import android.os.Bundle
import android.view.Display
import androidx.compose.runtime.State
import androidx.compose.ui.platform.ComposeView
import com.kerygmaflow.features.stage.AudienceStage
import com.kerygmaflow.model.StageState

/**
 * Extended external display (`android.app.Presentation`) for Cast / Miracast / USB-C HDMI.
 * Renders the clean 16:9 `AudienceStage` independently from the preacher's tablet/phone console.
 */
class StagePresentation(
    context: Context,
    display: Display,
    private val stageState: State<StageState>
) : Presentation(context, display) {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val composeView = ComposeView(context).apply {
            setContent {
                AudienceStage(state = stageState.value)
            }
        }
        setContentView(composeView)
    }
}
