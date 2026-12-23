import java.io.ByteArrayOutputStream;
import java.io.Externalizable;
import java.io.ObjectStreamClass;
import java.io.ObjectStreamField;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import javax.management.ObjectName;

import org.jboss.marshalling.Marshaller;
import org.jboss.marshalling.MarshallerFactory;
import org.jboss.marshalling.Marshalling;
import org.jboss.marshalling.MarshallingConfiguration;

import com.alcatel.axs.api.bidm.CustomerCriteria;
import com.alcatel.axs.api.bidm.CustomerCriteriaAttribute;
import com.alcatel.axs.api.bidm.CustomerOperator;
import com.alcatel.axs.management.MObjectType;

/**
 * Oráculo local: gera, com o river do próprio cliente AMS, os bytes que o Rust tem de reproduzir
 * para {@code SmaService.findCustomers}. NÃO abre conexão nenhuma.
 *
 * <pre>
 * javac -encoding UTF-8 -cp "AMS\plugins\...platform...\lib\*" -d SAIDA_CLASSES OraculoRiver.java
 * java  -cp "AMS\plugins\...platform...\lib\*;SAIDA_CLASSES" OraculoRiver PASTA_DE_SAIDA
 * </pre>
 *
 * Grava findCustomers-molde.bin (só a lista de critérios) e findCustomers-invoke.bin (o fluxo do
 * marshaller de um invoke completo), e imprime classe, SUID e campos.
 */
public class OraculoRiver {
    /** Igual a {@code busca::MARCADOR_SERIAL}. */
    private static final String MARCADOR = "AMSJMXMOLDESERIAL";

    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            System.out.println("uso: OraculoRiver <pasta-de-saida>");
            System.exit(2);
        }
        for (Class<?> c : new Class<?>[] {CustomerCriteria.class, CustomerCriteriaAttribute.class,
                MObjectType.class, CustomerOperator.class}) {
            descrever(c);
        }

        /* Mesma construcao do PocAms.java, que ja devolveu resultado no AMS. */
        Map<MObjectType, List<CustomerCriteriaAttribute>> mapa =
                new HashMap<MObjectType, List<CustomerCriteriaAttribute>>();
        mapa.put(new MObjectType("nemodel.iSAM.6.2:service=ont,type=mobject"),
                Arrays.asList(new CustomerCriteriaAttribute("bponOntSerialNumber")));
        List<CustomerCriteria> criterios = new ArrayList<CustomerCriteria>();
        criterios.add(new CustomerCriteria(mapa, CustomerOperator.EQUAL, MARCADOR));

        MarshallerFactory fabrica = Marshalling.getProvidedMarshallerFactory("river");
        MarshallingConfiguration conf = new MarshallingConfiguration();
        conf.setVersion(2);

        ByteArrayOutputStream molde = new ByteArrayOutputStream();
        Marshaller m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(molde));
        m.writeObject(criterios);
        m.finish();

        /* Mesma sequencia do ClientConnection.invoke do remoting-jmx v2. */
        ByteArrayOutputStream invoke = new ByteArrayOutputStream();
        m = fabrica.createMarshaller(conf);
        m.start(Marshalling.createByteOutput(invoke));
        m.writeObject(new ObjectName("application.sma:service=SmaService"));
        m.writeByte(0x08);
        m.writeUTF("findCustomers");
        m.writeByte(0x05);
        m.writeInt(1);
        m.writeObject(criterios);
        m.writeByte(0x09);
        m.writeInt(1);
        m.writeUTF("java.util.List");
        m.finish();

        Files.write(Paths.get(args[0], "findCustomers-molde.bin"), molde.toByteArray());
        Files.write(Paths.get(args[0], "findCustomers-invoke.bin"), invoke.toByteArray());
        System.out.println("molde " + molde.size() + " bytes, invoke " + invoke.size() + " bytes");
    }

    private static void descrever(Class<?> c) {
        ObjectStreamClass d = ObjectStreamClass.lookup(c);
        if (d == null) {
            System.out.println(c.getName() + " NAO serializavel");
            return;
        }
        System.out.println(c.getName() + " suid=" + d.getSerialVersionUID() + " enum=" + c.isEnum()
                + " externalizable=" + Externalizable.class.isAssignableFrom(c));
        for (ObjectStreamField f : d.getFields()) {
            System.out.println("    " + f.getType().getName() + " " + f.getName());
        }
    }
}
