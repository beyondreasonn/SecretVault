package com.secretvault.app.ui

import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import com.secretvault.app.R

/** Single icon vocabulary backed by project vector drawables (Material Symbols Rounded, Apache-2.0). */
object SvIcons {
    val accessibility = R.drawable.ic_sv_accessibility
    val account = R.drawable.ic_sv_account
    val add = R.drawable.ic_sv_add
    val archive = R.drawable.ic_sv_archive
    val arrow_back = R.drawable.ic_sv_arrow_back
    val arrow_forward = R.drawable.ic_sv_arrow_forward
    val attach = R.drawable.ic_sv_attach
    val bell = R.drawable.ic_sv_bell
    val bolt = R.drawable.ic_sv_bolt
    val book = R.drawable.ic_sv_book
    val check = R.drawable.ic_sv_check
    val check_circle = R.drawable.ic_sv_check_circle
    val chevron_left = R.drawable.ic_sv_chevron_left
    val chevron_right = R.drawable.ic_sv_chevron_right
    val clean = R.drawable.ic_sv_clean
    val close = R.drawable.ic_sv_close
    val cloud_off = R.drawable.ic_sv_cloud_off
    val copy = R.drawable.ic_sv_copy
    val dark_mode = R.drawable.ic_sv_dark_mode
    val database = R.drawable.ic_sv_database
    val delete = R.drawable.ic_sv_delete
    val delete_forever = R.drawable.ic_sv_delete_forever
    val devices = R.drawable.ic_sv_devices
    val document = R.drawable.ic_sv_document
    val download = R.drawable.ic_sv_download
    val edit = R.drawable.ic_sv_edit
    val encrypted = R.drawable.ic_sv_encrypted
    val error = R.drawable.ic_sv_error
    val expand_less = R.drawable.ic_sv_expand_less
    val expand_more = R.drawable.ic_sv_expand_more
    val eye = R.drawable.ic_sv_eye
    val eye_off = R.drawable.ic_sv_eye_off
    val file_download = R.drawable.ic_sv_file_download
    val filter = R.drawable.ic_sv_filter
    val folder = R.drawable.ic_sv_folder
    val folder_managed = R.drawable.ic_sv_folder_managed
    val folder_open = R.drawable.ic_sv_folder_open
    val folder_zip = R.drawable.ic_sv_folder_zip
    val forum = R.drawable.ic_sv_forum
    val gem = R.drawable.ic_sv_gem
    val gpp_good = R.drawable.ic_sv_gpp_good
    val graph = R.drawable.ic_sv_graph
    val grid_view = R.drawable.ic_sv_grid_view
    val help = R.drawable.ic_sv_help
    val history = R.drawable.ic_sv_history
    val home = R.drawable.ic_sv_home
    val info = R.drawable.ic_sv_info
    val inventory = R.drawable.ic_sv_inventory
    val key = R.drawable.ic_sv_key
    val library = R.drawable.ic_sv_library
    val light_mode = R.drawable.ic_sv_light_mode
    val lightbulb = R.drawable.ic_sv_lightbulb
    val link = R.drawable.ic_sv_link
    val lock = R.drawable.ic_sv_lock
    val lock_open = R.drawable.ic_sv_lock_open
    val lock_reset = R.drawable.ic_sv_lock_reset
    val menu = R.drawable.ic_sv_menu
    val more_vert = R.drawable.ic_sv_more_vert
    val motion_off = R.drawable.ic_sv_motion_off
    val music = R.drawable.ic_sv_music
    val note_add = R.drawable.ic_sv_note_add
    val notes = R.drawable.ic_sv_notes
    val offline_bolt = R.drawable.ic_sv_offline_bolt
    val palette = R.drawable.ic_sv_palette
    val phone = R.drawable.ic_sv_phone
    val phone_lock = R.drawable.ic_sv_phone_lock
    val pin = R.drawable.ic_sv_pin
    val play = R.drawable.ic_sv_play
    val power = R.drawable.ic_sv_power
    val premium = R.drawable.ic_sv_premium
    val receipt = R.drawable.ic_sv_receipt
    val refresh = R.drawable.ic_sv_refresh
    val restore = R.drawable.ic_sv_restore
    val rocket = R.drawable.ic_sv_rocket
    val search = R.drawable.ic_sv_search
    val security = R.drawable.ic_sv_security
    val settings = R.drawable.ic_sv_settings
    val shield = R.drawable.ic_sv_shield
    val sort = R.drawable.ic_sv_sort
    val sparkle = R.drawable.ic_sv_sparkle
    val stars = R.drawable.ic_sv_stars
    val stop = R.drawable.ic_sv_stop
    val storage = R.drawable.ic_sv_storage
    val swap = R.drawable.ic_sv_swap
    val tag = R.drawable.ic_sv_tag
    val task = R.drawable.ic_sv_task
    val terminal = R.drawable.ic_sv_terminal
    val text_fields = R.drawable.ic_sv_text_fields
    val timeline = R.drawable.ic_sv_timeline
    val touch = R.drawable.ic_sv_touch
    val transfer = R.drawable.ic_sv_transfer
    val tune = R.drawable.ic_sv_tune
    val upload = R.drawable.ic_sv_upload
    val upload_file = R.drawable.ic_sv_upload_file
    val verified = R.drawable.ic_sv_verified
    val vibration = R.drawable.ic_sv_vibration
    val view_list = R.drawable.ic_sv_view_list
    val volume = R.drawable.ic_sv_volume
    val warning = R.drawable.ic_sv_warning
    val widgets = R.drawable.ic_sv_widgets
    val wifi_off = R.drawable.ic_sv_wifi_off
}

@Composable
fun SvIcon(
    icon: Int,
    contentDescription: String?,
    modifier: Modifier = Modifier,
    tint: Color = LocalContentColor.current,
) {
    Icon(painter = painterResource(icon), contentDescription = contentDescription, modifier = modifier, tint = tint)
}
