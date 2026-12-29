//! Un SVG puede usar una pieza dentro de otra, muchas veces: con pocas líneas se piden millones de
//! copias. Acá se cuenta cuánto crecería, sin hacerlo crecer.

use resvg::usvg::roxmltree::{Document, Node};
use std::collections::HashMap;

/// Hasta cuántas piezas puede llegar un dibujo.
const MAX_PIEZAS: u64 = 1_500_000;
/// Hasta cuántas, una adentro de otra.
const MAX_ENCADENADAS: u32 = 1000;

/// Cuántas piezas tendría el dibujo con todas sus copias, o nada si son demasiadas.
pub(super) fn piezas(doc: &Document) -> Option<u64> {
    let nodos: Vec<Node> = doc.root().descendants().collect();
    let mut por_id: HashMap<&str, Vec<u32>> = HashMap::new();
    let mut estilos = String::new();
    for (i, n) in nodos.iter().enumerate() {
        if let Some(id) = n.attribute("id") {
            por_id.entry(id).or_default().push(i as u32);
        }
        if n.has_tag_name_("style") {
            estilos.extend(n.children().filter_map(|t| t.text()));
        }
    }
    let estilos = Estilos::leer(&estilos);

    // Lo que contiene o usa cada nodo, y cuántas veces.
    let mut usos: Vec<(u32, u64)> = Vec::with_capacity(nodos.len());
    let mut desde = Vec::with_capacity(nodos.len() + 1);
    for n in &nodos {
        desde.push(usos.len());
        usos.extend(n.children().map(|h| (h.id().get_usize() as u32, 1)));
        if !n.is_element() {
            continue;
        }
        let mut usar = |id: &str| {
            for &i in por_id.get(id).into_iter().flatten() {
                // Una marca se repite en cada punto de la línea.
                let veces = if nodos[i as usize].has_tag_name_("marker") {
                    let largo = |a| n.attribute(a).map_or(0, |v: &str| v.len());
                    1 + (largo("d") + largo("points")) as u64 / 2
                } else {
                    1
                };
                usos.push((i, veces));
            }
        };
        for a in n.attributes() {
            if a.name() == "href" {
                a.value().trim().strip_prefix('#').into_iter().for_each(&mut usar);
            } else {
                referencias(a.value(), &mut usar);
            }
        }
        estilos.de(n, &mut usar);
    }
    desde.push(usos.len());
    let usa = |i: u32| &usos[desde[i as usize]..desde[i as usize + 1]];

    // De adentro hacia afuera, sin recursión. Lo que se usa a sí mismo no se copia.
    #[derive(Clone, Copy, PartialEq)]
    enum Estado {
        Nuevo,
        Abierto,
        Listo,
    }
    let mut estado = vec![Estado::Nuevo; nodos.len()];
    let mut total = vec![(0u64, 0u32); nodos.len()];
    let mut pila = vec![0u32];
    while let Some(&i) = pila.last() {
        let k = i as usize;
        match estado[k] {
            Estado::Nuevo => {
                estado[k] = Estado::Abierto;
                pila.extend(
                    usa(i).iter().map(|u| u.0).filter(|&u| estado[u as usize] == Estado::Nuevo),
                );
            }
            Estado::Abierto => {
                pila.pop();
                let mut suma = peso(&nodos[k]);
                let mut hondo = 0;
                for &(u, veces) in usa(i) {
                    let (piezas, nivel) = total[u as usize];
                    suma = suma.saturating_add(piezas.saturating_mul(veces));
                    hondo = hondo.max(nivel);
                }
                if hondo >= MAX_ENCADENADAS {
                    return None;
                }
                total[k] = (suma, hondo + 1);
                estado[k] = Estado::Listo;
            }
            Estado::Listo => _ = pila.pop(),
        }
    }
    Some(total[0].0).filter(|&t| t <= MAX_PIEZAS)
}

/// De un texto se dibuja cada letra.
fn peso(n: &Node) -> u64 {
    if !n.is_text() {
        return n.is_element() as u64;
    }
    let se_dibuja = n.parent().is_some_and(|p| {
        ["text", "tspan", "textPath", "tref", "a"].iter().any(|t| p.has_tag_name_(t))
    });
    if se_dibuja { n.text().map_or(0, |t| t.trim().len() as u64) } else { 0 }
}

trait Etiqueta {
    fn has_tag_name_(&self, nombre: &str) -> bool;
}

impl Etiqueta for Node<'_, '_> {
    /// Sin mirar el espacio de nombres.
    fn has_tag_name_(&self, nombre: &str) -> bool {
        self.is_element() && self.tag_name().name() == nombre
    }
}

/// Cada `url(#id)` de un texto.
fn referencias(texto: &str, usar: &mut impl FnMut(&str)) {
    for resto in texto.split("url(").skip(1) {
        let resto = resto.trim_start_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        if let Some(resto) = resto.strip_prefix('#') {
            let fin = resto.find([')', '"', '\'']).unwrap_or(resto.len());
            usar(resto[..fin].trim());
        }
    }
}

/// Las reglas de CSS que usan alguna pieza. De cada selector interesa qué nombra, no cómo lo combina:
/// se pueden contar usos de más, nunca de menos.
#[derive(Default)]
struct Estilos {
    por_nombre: HashMap<String, Vec<String>>,
    para_todos: Vec<String>,
}

impl Estilos {
    fn leer(css: &str) -> Self {
        let mut e = Self::default();
        if !css.contains("url(") {
            return e;
        }
        let mut limpio = String::with_capacity(css.len());
        let mut resto = css;
        while let Some(i) = resto.find("/*") {
            limpio += &resto[..i];
            resto = resto[i + 2..].split_once("*/").map_or("", |r| r.1);
        }
        limpio += resto;
        for regla in limpio.split('}') {
            let Some((antes, cuerpo)) = regla.rsplit_once('{') else { continue };
            let selector = antes.rsplit('{').next().unwrap_or(antes);
            let mut ids = Vec::new();
            referencias(cuerpo, &mut |id| ids.push(id.to_owned()));
            if ids.is_empty() {
                continue;
            }
            for uno in selector.split(',') {
                // Lo que se elige es lo último; lo de antes solo dice dónde tiene que estar.
                let ultimo = uno.trim().rsplit([' ', '>', '+', '~', '\n', '\t', '\r']).next();
                let nombre = ultimo
                    .unwrap_or("")
                    .rsplit(['.', '#'])
                    .next()
                    .unwrap_or("")
                    .split([':', '['])
                    .next()
                    .unwrap_or("");
                if nombre.is_empty() || nombre == "*" || nombre.contains('\\') {
                    e.para_todos.extend(ids.iter().cloned());
                } else {
                    e.por_nombre.entry(nombre.to_owned()).or_default().extend(ids.iter().cloned());
                }
            }
        }
        e
    }

    fn de(&self, n: &Node, usar: &mut impl FnMut(&str)) {
        if self.por_nombre.is_empty() && self.para_todos.is_empty() {
            return;
        }
        let clases = n.attribute("class").unwrap_or("").split_ascii_whitespace();
        let nombres = clases.chain(n.attribute("id")).chain([n.tag_name().name()]);
        nombres
            .filter_map(|x| self.por_nombre.get(x))
            .chain([&self.para_todos])
            .flatten()
            .for_each(|id| usar(id));
    }
}
