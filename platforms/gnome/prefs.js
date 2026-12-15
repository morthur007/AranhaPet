import Adw from 'gi://Adw';
import Gtk from 'gi://Gtk';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';
import {SPECIES, ORIGINAL, listColonies, parseColony, validPopulation, describeColony} from './colonies.js';

export default class Prefs extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        const settings = this.getSettings();
        const page = new Adw.PreferencesPage({title: 'AranhaPet', icon_name: 'applications-games-symbolic'});
        const group = new Adw.PreferencesGroup({title: 'Apresentação', description: 'Estas alterações preservam o checkpoint. A escala efetiva pode ser menor se o habitat salvo não couber na área selecionada.'});
        const scale = new Adw.SpinRow({title: 'Tamanho das aranhas (px/mm)', subtitle: '10 = padrão; escala uniforme para aranhas e mundo', digits: 1, adjustment: new Gtk.Adjustment({lower: 2, upper: 16, step_increment: 0.5, page_increment: 1})});
        settings.bind('pixels-per-mm', scale, 'value', Gio.SettingsBindFlags.DEFAULT);
        group.add(scale);
        const fps = new Adw.ComboRow({title: 'Renderização', model: Gtk.StringList.new(['30 FPS', '60 FPS']), selected: settings.get_int('fps') === 30 ? 0 : 1});
        fps.connect('notify::selected', () => settings.set_int('fps', fps.selected === 0 ? 30 : 60));
        group.add(fps);
        const modes = ['primary','secondary','all'];
        const monitor = new Adw.ComboRow({title:'Habitat no desktop', subtitle:'Principal, primeiro secundário ou travessia contínua', model:Gtk.StringList.new(['Somente principal','Somente secundário','Todos os monitores conectados']), selected:Math.max(0,modes.indexOf(settings.get_string('monitor-mode')))});
        monitor.connect('notify::selected', () => {if(modes[monitor.selected]) settings.set_string('monitor-mode',modes[monitor.selected]);});
        group.add(monitor);
        for (const [key, title] of [['show-insects', 'Mostrar insetos'], ['show-water', 'Mostrar água'], ['show-patches', 'Mostrar marcadores de substrato'], ['show-corpses','Mostrar aranhas mortas']]) {
            const row = new Adw.SwitchRow({title});
            settings.bind(key, row, 'active', Gio.SettingsBindFlags.DEFAULT);
            group.add(row);
        }
        page.add(group);
        const colony = new Adw.PreferencesGroup({title:'Colônias salvas', description:'Troque de colônia sem apagar a anterior. A população e as dimensões físicas ficam registradas no checkpoint; não há reposição automática das mortes.'});
        let records = listColonies(settings.get_strv('saved-colonies'));
        const active = new Adw.ComboRow({title:'Colônia ativa', model:Gtk.StringList.new(records.map(describeColony)), selected:Math.max(0,records.findIndex(c=>c.record===settings.get_string('active-colony')))});
        colony.add(active);
        page.add(colony);
        const population = new Adw.PreferencesGroup({title:'Criar nova colônia', description:'Selecione quantidades iniciais (0 desativa o morfotipo). O habitat novo será dimensionado para o monitor e a escala escolhidos acima. A colônia atual será salva.'});
        const initial = parseColony(settings.get_string('active-colony')) ?? parseColony(ORIGINAL);
        const spins=SPECIES.map((name,i)=>{
            const row=new Adw.SpinRow({title:name,digits:0,adjustment:new Gtk.Adjustment({lower:0,upper:8,step_increment:1,page_increment:1,value:initial.counts[i]})});
            population.add(row);
            return row;
        });
        const status=new Adw.ActionRow({title:'População inicial'});
        const create=new Gtk.Button({label:'Criar e ativar',valign:Gtk.Align.CENTER});
        create.add_css_class('suggested-action');
        status.add_suffix(create);
        population.add(status);
        const counts=()=>spins.map(row=>Math.round(row.value));
        const update=()=>{
            const values=counts(), total=values.reduce((a,b)=>a+b,0);
            status.subtitle=`${total} de 8 aranhas · ${validPopulation(values)?'válido':'escolha entre 1 e 8 no total'}`;
            create.sensitive=validPopulation(values);
        };
        for(const row of spins) row.connect('notify::value',update);
        let refreshing=false;
        active.connect('notify::selected',()=>{
            if(refreshing) return;
            const c=records[active.selected];
            if(!c) return;
            settings.set_string('active-colony',c.record);
            spins.forEach((row,i)=>{row.value=c.counts[i];});
            update();
        });
        create.connect('clicked',()=>{
            const values=counts();
            if(!validPopulation(values)) return;
            const c=parseColony(`${GLib.uuid_string_random()}:${values.join(',')}`);
            if(!c) return;
            // Write the registry first, then activate its immutable identity.
            records=listColonies([...settings.get_strv('saved-colonies'),c.record]);
            if(!settings.set_strv('saved-colonies',records.filter(r=>r.id!=='original').map(r=>r.record)) || !settings.set_string('active-colony',c.record)) {
                status.subtitle='Não foi possível salvar as preferências';
                return;
            }
            refreshing=true;
            active.model=Gtk.StringList.new(records.map(describeColony));
            active.selected=records.findIndex(r=>r.id===c.id);
            refreshing=false;
            update();
        });
        update();
        page.add(population);
        window.add(page);
    }
}
