package app.glyph;

import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.support.v4.media.MediaBrowserCompat;

import androidx.annotation.NonNull;
import androidx.car.app.CarAppService;
import androidx.car.app.CarContext;
import androidx.car.app.CarToast;
import androidx.car.app.Screen;
import androidx.car.app.ScreenManager;
import androidx.car.app.Session;
import androidx.car.app.constraints.ConstraintManager;
import androidx.car.app.media.MediaPlaybackManager;
import androidx.car.app.media.model.MediaPlaybackTemplate;
import androidx.car.app.model.Action;
import androidx.car.app.model.CarIcon;
import androidx.car.app.model.GridItem;
import androidx.car.app.model.GridSection;
import androidx.car.app.model.Header;
import androidx.car.app.model.ItemList;
import androidx.car.app.model.Row;
import androidx.car.app.model.RowSection;
import androidx.car.app.model.SearchTemplate;
import androidx.car.app.model.SectionedItemTemplate;
import androidx.car.app.model.Tab;
import androidx.car.app.model.TabContents;
import androidx.car.app.model.TabTemplate;
import androidx.car.app.model.Template;
import androidx.car.app.validation.HostValidator;
import androidx.core.graphics.drawable.IconCompat;
import androidx.lifecycle.DefaultLifecycleObserver;
import androidx.lifecycle.LifecycleOwner;

import org.json.JSONObject;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Glyph's own pages on a car's screen, built like the phone app: Home, Library
 * and Search as tabs, lists with their songs, the player with the queue.
 *
 * Android Auto only runs this from an app of the Play Store (or on a developer
 * head unit); any other car shows the same content through the media browser
 * (PlaybackService, CarLibrary). Both ask glyph_app::car.
 */
public final class CarScreens extends CarAppService {

    /** Android Auto opens the player (its media card was tapped). */
    private static final String SHOW_PLAYBACK = "androidx.car.app.media.action.SHOW_MEDIA_PLAYBACK";
    private static final String HOME = "home", LIBRARY = "library", SEARCH = "search";

    @NonNull
    @Override
    public HostValidator createHostValidator() {
        if ((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            return HostValidator.ALLOW_ALL_HOSTS_VALIDATOR;
        }
        return new HostValidator.Builder(this).addAllowedHosts(androidx.car.app.R.array.hosts_allowlist_sample).build();
    }

    @NonNull
    @Override
    public Session onCreateSession() {
        return new GlyphSession();
    }

    /** The open pages, for a short message on them (main thread only). */
    private static CarContext shown;

    /** Shows a message over Glyph's pages; false when the car does not show them. */
    static boolean say(String text) {
        if (shown == null) {
            return false;
        }
        CarToast.makeText(shown, text, CarToast.LENGTH_LONG).show();
        return true;
    }

    private static final class GlyphSession extends Session {
        private MediaBrowserCompat browser;

        @NonNull
        @Override
        public Screen onCreateScreen(@NonNull Intent intent) {
            CarContext car = getCarContext();
            // Starts the service (and Glyph's core) and gives the car its player.
            browser = new MediaBrowserCompat(car, new ComponentName(car, PlaybackService.class),
                    new MediaBrowserCompat.ConnectionCallback() {
                        @Override
                        public void onConnected() {
                            car.getCarService(MediaPlaybackManager.class).registerMediaPlaybackToken(browser.getSessionToken());
                        }
                    }, null);
            browser.connect();
            getLifecycle().addObserver(new DefaultLifecycleObserver() {
                @Override
                public void onStart(@NonNull LifecycleOwner owner) {
                    shown = car;
                }

                @Override
                public void onStop(@NonNull LifecycleOwner owner) {
                    shown = null;
                }

                @Override
                public void onDestroy(@NonNull LifecycleOwner owner) {
                    browser.disconnect();
                }
            });
            Screen main = new MainScreen(car);
            if (SHOW_PLAYBACK.equals(intent.getAction())) {
                car.getCarService(ScreenManager.class).push(main);
                return new PlayerScreen(car);
            }
            return main;
        }

        @Override
        public void onNewIntent(@NonNull Intent intent) {
            if (SHOW_PLAYBACK.equals(intent.getAction())) {
                openPlayer(getCarContext());
            }
        }
    }

    private static void openPlayer(CarContext car) {
        ScreenManager screens = car.getCarService(ScreenManager.class);
        if (!(screens.getTop() instanceof PlayerScreen)) {
            screens.push(new PlayerScreen(car));
        }
    }

    /** A page that asks Glyph's core for its content off the main thread. */
    private abstract static class Page extends Screen {
        /** Which answer is wanted: an older one arriving late is dropped. */
        private final Map<String, Integer> asked = new HashMap<>();

        Page(CarContext car) {
            super(car);
        }

        interface Answer {
            void take(CarLibrary.Page page);
        }

        final void load(String slot, String cmd, String arg, Answer answer) {
            Integer before = asked.get(slot);
            int turn = before == null ? 1 : before + 1;
            asked.put(slot, turn);
            CarLibrary.ask(getCarContext(), cmd, arg, page -> {
                Integer now = asked.get(slot);
                if (now != null && now == turn) {
                    answer.take(page);
                    invalidate();
                }
            });
        }

        final CarIcon icon(int res) {
            return new CarIcon.Builder(IconCompat.createWithResource(getCarContext(), res)).build();
        }

        final CarIcon cover(CarLibrary.Entry e) {
            return new CarIcon.Builder(IconCompat.createWithContentUri(CarArt.uri(getCarContext(), e.id, e.version))).build();
        }

        final void open(CarLibrary.Entry e) {
            if (e.isList()) {
                getScreenManager().push(new ListScreen(getCarContext(), e));
            } else {
                play(e.id);
            }
        }

        final void play(String id) {
            CarLibrary.ask(getCarContext(), "play", id, null);
            openPlayer(getCarContext());
        }

        final Row row(CarLibrary.Entry e) {
            Row.Builder r = new Row.Builder().setTitle(e.title).setImage(cover(e), Row.IMAGE_TYPE_LARGE)
                    .setOnClickListener(() -> open(e));
            if (!e.subtitle.isEmpty()) {
                r.addText(e.subtitle);
            }
            if (e.isList()) {
                r.setBrowsable(true);
            }
            return r.build();
        }

        final GridItem tile(CarLibrary.Entry e) {
            GridItem.Builder g = new GridItem.Builder().setTitle(e.title).setImage(cover(e), GridItem.IMAGE_TYPE_LARGE)
                    .setOnClickListener(() -> open(e));
            if (!e.subtitle.isEmpty()) {
                g.setText(e.subtitle);
            }
            return g.build();
        }

        /** How many entries this car shows at most on one page. */
        final int limit(int type) {
            return Math.max(6, getCarContext().getCarService(ConstraintManager.class).getContentLimit(type));
        }

        /** The shelves of Home and Library: one row of covers under each title. */
        final Template shelves(CarLibrary.Page page) {
            SectionedItemTemplate.Builder t = new SectionedItemTemplate.Builder();
            if (page == null) {
                return t.setLoading(true).build();
            }
            if (page.entries.isEmpty()) {
                return t.addSection(new RowSection.Builder().setNoItemsMessage(page.empty).build()).build();
            }
            int left = limit(ConstraintManager.CONTENT_LIMIT_TYPE_GRID);
            GridSection.Builder section = null;
            String group = null;
            for (CarLibrary.Entry e : page.entries) {
                if (left-- <= 0) {
                    break;
                }
                if (section == null || !e.group.equals(group)) {
                    if (section != null) {
                        t.addSection(section.build());
                    }
                    group = e.group;
                    section = new GridSection.Builder().setItemSize(GridSection.ITEM_SIZE_LARGE);
                    if (!group.isEmpty()) {
                        section.setTitle(group);
                    }
                }
                section.addItem(tile(e));
            }
            return t.addSection(section.build()).build();
        }
    }

    private static final class MainScreen extends Page {
        private final Map<String, CarLibrary.Page> pages = new HashMap<>();
        /** What a search found; before one, what was searched for lately. */
        private CarLibrary.Page found, searches;
        private JSONObject labels = new JSONObject();
        private String tab = HOME, words = "";
        private boolean searching;

        MainScreen(CarContext car) {
            super(car);
            CarLibrary.labels(car, l -> {
                labels = l;
                invalidate();
            });
            Runnable changed = () -> {
                refresh(HOME);
                refresh(LIBRARY);
                load("searches", "browse", CarLibrary.SEARCHES, page -> searches = page);
            };
            getLifecycle().addObserver(new DefaultLifecycleObserver() {
                @Override
                public void onStart(@NonNull LifecycleOwner owner) {
                    CarLibrary.onChange = changed;
                    changed.run();
                }

                @Override
                public void onDestroy(@NonNull LifecycleOwner owner) {
                    if (CarLibrary.onChange == changed) {
                        CarLibrary.onChange = null;
                    }
                }
            });
        }

        private void refresh(String which) {
            load(which, "browse", HOME.equals(which) ? CarLibrary.HOME : CarLibrary.LIBRARY, page -> pages.put(which, page));
        }

        private void find(String text) {
            words = text;
            searching = !text.trim().isEmpty();
            found = null;
            if (searching) {
                load(SEARCH, "search", text, page -> {
                    found = page;
                    searching = false;
                });
            }
            invalidate();
        }

        private Tab tab(String id, String fallback, int icon) {
            return new Tab.Builder().setContentId(id).setTitle(labels.optString(id, fallback)).setIcon(icon(icon)).build();
        }

        @NonNull
        @Override
        public Template onGetTemplate() {
            return new TabTemplate.Builder(new TabTemplate.TabCallback() {
                @Override
                public void onTabSelected(@NonNull String id) {
                    tab = id;
                    invalidate();
                }
            })
                    .setHeaderAction(Action.APP_ICON)
                    .addTab(tab(HOME, "Home", R.drawable.car_home))
                    .addTab(tab(LIBRARY, "Library", R.drawable.car_library))
                    .addTab(tab(SEARCH, "Search", R.drawable.car_search))
                    .setActiveTabContentId(tab)
                    .setTabContents(new TabContents.Builder(SEARCH.equals(tab) ? search() : shelves(pages.get(tab))).build())
                    .build();
        }

        private Template search() {
            SearchTemplate.Builder t = new SearchTemplate.Builder(new SearchTemplate.SearchCallback() {
                @Override
                public void onSearchSubmitted(@NonNull String text) {
                    find(text);
                }
            }).setInitialSearchText(words).setShowKeyboardByDefault(false).setSearchHint(labels.optString(SEARCH, "Search"));
            if (searching) {
                return t.setLoading(true).build();
            }
            CarLibrary.Page shown = found != null ? found : searches;
            if (shown != null) {
                ItemList.Builder list = new ItemList.Builder().setNoItemsMessage(shown.empty);
                int left = limit(ConstraintManager.CONTENT_LIMIT_TYPE_LIST);
                for (CarLibrary.Entry e : shown.entries) {
                    if (left-- <= 0) {
                        break;
                    }
                    list.addItem(row(e));
                }
                t.setItemList(list.build());
            }
            return t.build();
        }
    }

    /** A playlist, mix, album: its songs, played from the one that is tapped. */
    private static final class ListScreen extends Page {
        private final CarLibrary.Entry list;
        private CarLibrary.Page page;

        ListScreen(CarContext car, CarLibrary.Entry list) {
            super(car);
            this.list = list;
            load("list", "browse", list.id, p -> page = p);
        }

        @NonNull
        @Override
        public Template onGetTemplate() {
            Header.Builder header = new Header.Builder().setStartHeaderAction(Action.BACK).setTitle(list.title);
            SectionedItemTemplate.Builder t = new SectionedItemTemplate.Builder();
            if (page == null) {
                return t.setHeader(header.build()).setLoading(true).build();
            }
            RowSection.Builder songs = new RowSection.Builder().setNoItemsMessage(page.empty);
            int left = limit(ConstraintManager.CONTENT_LIMIT_TYPE_LIST);
            for (CarLibrary.Entry e : page.entries) {
                if (e.isButton()) {
                    header.addEndHeaderAction(new Action.Builder()
                            .setIcon(icon("shuffle".equals(e.kind) ? R.drawable.ic_shuffle : R.drawable.car_play))
                            .setOnClickListener(() -> play(e.id)).build());
                } else if (left-- > 0) {
                    songs.addItem(row(e));
                }
            }
            return t.setHeader(header.build()).addSection(songs.build()).build();
        }
    }

    private static final class PlayerScreen extends Page {
        PlayerScreen(CarContext car) {
            super(car);
        }

        @NonNull
        @Override
        public Template onGetTemplate() {
            return new MediaPlaybackTemplate.Builder().setHeader(new Header.Builder()
                    .setStartHeaderAction(Action.BACK)
                    .setTitle("Glyph")
                    .addEndHeaderAction(new Action.Builder().setIcon(icon(R.drawable.car_queue))
                            .setOnClickListener(() -> getScreenManager().push(new QueueScreen(getCarContext()))).build())
                    .build()).build();
        }
    }

    private static final class QueueScreen extends Page {
        private List<CarLibrary.QueueSong> songs;
        private String title = "";

        QueueScreen(CarContext car) {
            super(car);
            CarLibrary.labels(car, l -> {
                title = l.optString("queue");
                invalidate();
            });
            CarLibrary.queue(car, q -> {
                songs = q;
                invalidate();
            });
        }

        @NonNull
        @Override
        public Template onGetTemplate() {
            Header header = new Header.Builder().setStartHeaderAction(Action.BACK).setTitle(title.isEmpty() ? "Glyph" : title).build();
            SectionedItemTemplate.Builder t = new SectionedItemTemplate.Builder().setHeader(header);
            if (songs == null) {
                return t.setLoading(true).build();
            }
            RowSection.Builder rows = new RowSection.Builder();
            int left = limit(ConstraintManager.CONTENT_LIMIT_TYPE_LIST);
            for (CarLibrary.QueueSong s : songs) {
                if (left-- <= 0) {
                    break;
                }
                rows.addItem(new Row.Builder().setTitle(s.title).addText(s.artist).setOnClickListener(() -> {
                    s.play(getCarContext());
                    finish();
                }).build());
            }
            return t.addSection(rows.build()).build();
        }
    }
}
