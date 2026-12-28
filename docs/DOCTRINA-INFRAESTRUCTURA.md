# Doctrina de infraestructura

MVS-R es **infraestructura**, no un juego. Los juegos son sus **clientes y
pruebas**, no su spec. La ambición se expresa en contenido y prioridad; esta
doctrina es el presupuesto que impide que el último cliente arrastre el motor
a un DSL de ficción.

## Reglas

1. **La infraestructura es el producto; los juegos son pruebas.** Los labs y
   clientes ejercitan la pila; no la definen.
2. **Generalizar el verbo, jamás la ficción.** Cero verbos o campos de
   cliente en el motor. Las políticas viven en el contenido sobre primitivas
   generales (`MoverA`, `Disparo`, dominios/vista, drops, recetas, eventos).
3. **Cada capa tiene su frontera.** Cuerpo/cinemática · percepción/eventos ·
   memoria/blackboard · objetivos/políticas · reacciones evento→objetivo ·
   utility sobre ofertas · acciones/órdenes · scheduler · contenido. Una
   necesidad nueva se mapea a una capa; si no, la capa está mal.
4. **Dos clientes o un lab.** Una primitiva general no entra con un solo
   cliente: un cliente no demuestra generalidad. La excepción se justifica con
   costo y trigger.
5. **Una forma por concepto.** Si dos formas hacen lo mismo, una muere; la
   nueva reemplaza a la vieja, no se suma.
6. **Cada capacidad paga su costo.** Schema/save/docs/tests/validación; si no,
   no entra. El «no» es parte del diseño.
7. **El QUÉ y el CÓMO.** El contenido decide qué juego o capacidad se pide; la
   sesión traduce a la primitiva general o difiere. Las decisiones de modelo,
   vocabulario y migración son de la sesión, con su porqué escrito.
8. **Sin cliente/trigger, se aparca o se borra.** El cementerio se revisa; no
   se acumula por si acaso.
9. **La ambición va en contenido y prioridad**, no en campos del motor.
10. **Verificación en frío.** Estilo y hechos se comprueban con un candado
    reproducible; la confianza propia no verifica.
11. **Cero referencias externas.** Ningún texto del repo (docs, README,
    comentarios, tests, schemas, contenido ni mensajes de error) nombra juegos
    ni motores ajenos. La única referencia histórica admitida es MVS-T/MVST,
    nuestro propio error de origen: MVS-R no lo conoce ni depende de él, no
    importa su modelo ni cita sus piezas como autoridad. MVS-R solo habla de
    sí mismo y de su corpus.

## La pila (no se mezcla)

```
contenido (políticas, pesos, objetivos, reacciones evento→objetivo)
        ↓
decisión (utility sobre las ofertas de agencia, mismo catálogo humano/IA)
        ↓
acción (órdenes existentes: MoverA, Velocidad, Rumbo, Disparo, Var,
         TransferirItem, Engendrar; producir/recolectar son composición
         de cliente, no órdenes)
        ↓
percepción/eventos + memoria/blackboard + scheduler (bandas)
        ↓
cuerpo/cinemática compartida (pos, vel, fric, agilidad, rumbo, giro)
```

El proyectil es un **cuerpo con vida útil y colisión**, no un caso especial:
comparte cinemática con el actor; el actor añade controlador/HP/bolsas. La
inercia, la rotación y el 3D/2.5D son ejes del cuerpo, no verbos de juego. La
inercia se comparte por la **misma función** (`fric` del proyectil pasa por la
fricción del cuerpo); la agilidad del proyectil es su `guiado`.

## Diente mecánico

`motor-reloj/tests/doctrina.rs` recorre `contenido/` y falla si un manifiesto
introduce claves del vocabulario de cliente de otra capa/estilo (lista
`PROHIBIDAS` en el test). Es la marca viva de la regla 2: una clave prohibida
es un error de doctrina, no un warning.

El mismo test recorre todos los textos del repo y falla si aparece el nombre de
un juego o motor externo; la lista de nombres prohibidos viaja codificada en
bytes dentro del propio test para no reintroducir la mención que prohíbe. Es
la marca viva de la regla 11.
